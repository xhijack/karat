//! Nested set tree (`frappe/utils/nestedset.py`): the `NestedSet` class for custom DocTypes with `is_tree`
//! (`model/document.py:import_controller` 134-135) and `rebuild_tree`.
//!
//! `lft`/`rgt` of the whole table are shifted in the save transaction, with upstream's statement order and row locks:
//! the document row (`load_doc_before_save`) and its parent are locked `FOR UPDATE`, then every shifting `UPDATE` locks
//! the rows it passes. Two concurrent saves therefore run in order, or one of them fails (1020/1213) and its whole
//! transaction is rolled back.
//!
//! Rename (`before_rename`, `after_rename`) does not exist yet (S-DOC-12): it is answered with D-4 so that the
//! `old_parent` of the children is not left behind.

use crate::controller::{DocController, Event};
use crate::share::bold;
use crate::{DocState, load, pyval};
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_perm::user_perm::scrub;
use serde_json::Value as Json;
use std::collections::HashMap;

const OLD_PARENT: &str = "old_parent";

pub const EVENTS: &[Event] = &[
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnTrash,
    Event::BeforeRename,
    Event::AfterRename,
];

/// The `NestedSet(Document)` class.
#[derive(Debug, Default, Clone, Copy)]
pub struct NestedSet;

impl DocController for NestedSet {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::AfterInsert => clear_user_permissions(ctx, st).await?,
                Event::OnUpdate => {
                    update_nsm(ctx, st).await?;
                    validate_ledger(ctx, st).await?;
                }
                Event::OnTrash => on_trash(ctx, st).await?,
                // STUB S-DOC-12: `NestedSet.before_rename`/`after_rename`.
                _ => {
                    return Err(FrappeError::not_implemented(format!(
                        "NestedSet.{} {}",
                        ev.as_str(),
                        st.doc.doctype
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Parent field of the tree: `meta.nsm_parent_field`, or `parent_<scrub(doctype)>`.
pub fn parent_field(meta: &DocMeta) -> String {
    match meta.get_str("nsm_parent_field") {
        Some(f) if !f.is_empty() => f.to_owned(),
        _ => format!("parent_{}", scrub(&meta.name)),
    }
}

/// Table and parent field of one tree DocType, already quoted for SQL.
struct Tree {
    table: String,
    parent: String,
}

impl Tree {
    fn of(meta: &DocMeta, parent_field: &str) -> Self {
        Self {
            table: karat_db::quote_ident(&karat_db::table_name(&meta.name)),
            parent: karat_db::quote_ident(parent_field),
        }
    }

    async fn update(
        &self,
        ctx: &mut Ctx,
        set: &str,
        cond: &str,
        params: &[Value],
    ) -> FrappeResult<()> {
        let sql = format!("UPDATE {} SET {set} WHERE {cond}", self.table);
        karat_db::execute(&mut ctx.db, &sql, params).await?;
        Ok(())
    }

    /// `lft` and `rgt` of the parent, locked `FOR UPDATE`. A parent that does not exist was already rejected by the
    /// Link check.
    async fn lock(&self, ctx: &mut Ctx, name: &Value) -> FrappeResult<(i64, i64)> {
        let sql = format!(
            "SELECT `lft`, `rgt` FROM {} WHERE `name`=? FOR UPDATE",
            self.table
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, &[key(name)]).await?;
        let row = rows.first().ok_or_else(|| {
            FrappeError::new(
                ExcType::TypeError,
                "cannot unpack non-iterable NoneType object",
            )
        })?;
        Ok((int(row.get("lft")), int(row.get("rgt"))))
    }

    /// One aggregate number (`NULL` = None).
    async fn number(&self, ctx: &mut Ctx, expr: &str, cond: &str) -> FrappeResult<Option<i64>> {
        let sql = format!("SELECT {expr} AS `n` FROM {} WHERE {cond}", self.table);
        let rows = karat_db::sql(&mut ctx.db, &sql, &[]).await?;
        let n = rows.first().and_then(|r| r.get("n"));
        Ok(n.filter(|v| !v.is_null()).map(|v| int(Some(v))))
    }

    async fn any(&self, ctx: &mut Ctx, cond: &str, params: &[Value]) -> FrappeResult<bool> {
        let sql = format!("SELECT `name` FROM {} WHERE {cond} LIMIT 1", self.table);
        Ok(!karat_db::sql(&mut ctx.db, &sql, params).await?.is_empty())
    }
}

/// Document name as text: a Link column is always varchar, and MariaDB's numeric comparison matches other names
/// (DEV-46).
fn key(name: &Value) -> Value {
    Value::Str(pyval::cstr(name))
}

fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(i)) => *i,
        Some(Value::Float(f)) => *f as i64,
        Some(Value::Str(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

/// `doc.get(field) or None`.
fn link(st: &DocState, field: &str) -> Option<Value> {
    st.doc.get(field).filter(|v| pyval::truthy(v)).cloned()
}

fn name_of(st: &DocState) -> Value {
    st.doc.get("name").cloned().unwrap_or(Value::Null)
}

/// `update_nsm(doc)`: insert or move the node, store `old_parent`, then `doc.reload()`.
async fn update_nsm(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let field = parent_field(st.meta());
    let tree = Tree::of(st.meta(), &field);
    let name = key(&name_of(st));
    restore_nsm_fields(ctx, st, &tree, &name).await?;
    let (parent, old_parent) = (link(st, &field), link(st, OLD_PARENT));
    let (lft, rgt) = (int(st.doc.get("lft")), int(st.doc.get("rgt")));
    let moved = match (&old_parent, &parent) {
        (None, None) => false,
        (Some(a), Some(b)) => !pyval::py_eq(a, b),
        _ => true,
    };
    if lft == 0 && rgt == 0 {
        add_node(ctx, &tree, &name, parent.as_ref()).await?;
    } else if moved {
        move_node(ctx, &tree, &name, parent.as_ref(), lft, rgt).await?;
    }
    let old_parent = parent.unwrap_or_else(|| Value::from(""));
    tree.update(ctx, "`old_parent`=?", "`name`=?", &[old_parent, name])
        .await?;
    reload(ctx, st).await
}

/// `restore_nsm_fields`: `lft`, `rgt`, and `old_parent` sent by the client are replaced by the stored values.
async fn restore_nsm_fields(
    ctx: &mut Ctx,
    st: &mut DocState,
    tree: &Tree,
    name: &Value,
) -> FrappeResult<()> {
    let (lft, rgt, old_parent) = if st.flags.in_insert {
        (0, 0, Value::Null)
    } else if let Some(saved) = &st.doc_before_save {
        let old = saved.get(OLD_PARENT).cloned().unwrap_or(Value::Null);
        (int(saved.get("lft")), int(saved.get("rgt")), old)
    } else {
        return Ok(()); // not a save, e.g. on_trash
    };
    st.doc.set("lft", Value::Int(lft));
    st.doc.set("rgt", Value::Int(rgt));
    st.doc.set(OLD_PARENT, old_parent);
    let params = [Value::Int(lft), Value::Int(rgt), name.clone()];
    tree.update(ctx, "`lft`=?, `rgt`=?", "`name`=?", &params)
        .await
}

/// `update_add_node`: a new node becomes the last child of `parent`, or the last root.
async fn add_node(
    ctx: &mut Ctx,
    tree: &Tree,
    name: &Value,
    parent: Option<&Value>,
) -> FrappeResult<()> {
    let right = if let Some(parent) = parent {
        let (lft, rgt) = tree.lock(ctx, parent).await?;
        validate_loop(ctx, tree, name, lft, rgt).await?;
        rgt
    } else {
        let root = format!("COALESCE({}, '')=''", tree.parent);
        tree.number(ctx, "COALESCE(MAX(`rgt`), 0)+1", &root)
            .await?
            .unwrap_or(1)
    };
    let right = if right == 0 { 1 } else { right };
    let at = [Value::Int(right)];
    tree.update(ctx, "`rgt`=`rgt`+2", "`rgt`>=?", &at).await?;
    tree.update(ctx, "`lft`=`lft`+2", "`lft`>=?", &at).await?;
    let slot = [Value::Int(right), Value::Int(right + 1)];
    if tree.any(ctx, "`lft`=? OR `rgt`=?", &slot).await? {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Nested set error. Please contact the Administrator.",
        ));
    }
    let [lft, rgt] = slot;
    tree.update(
        ctx,
        "`lft`=?, `rgt`=?",
        "`name`=?",
        &[lft, rgt, name.clone()],
    )
    .await
}

/// `update_move_node`: the subtree `lft..rgt` is moved to be the last child of `parent`, or the last root.
async fn move_node(
    ctx: &mut Ctx,
    tree: &Tree,
    name: &Value,
    parent: Option<&Value>,
    lft: i64,
    rgt: i64,
) -> FrappeResult<()> {
    if let Some(parent) = parent {
        let (new_lft, new_rgt) = tree.lock(ctx, parent).await?;
        validate_loop(ctx, tree, name, new_lft, new_rgt).await?;
    }
    let (l, r) = (Value::Int(lft), Value::Int(rgt));
    // The subtree is set aside to negative numbers, then its gap is closed.
    tree.update(
        ctx,
        "`lft`=-`lft`, `rgt`=-`rgt`",
        "`lft`>=? AND `rgt`<=?",
        &[l.clone(), r.clone()],
    )
    .await?;
    let diff = Value::Int(rgt - lft + 1);
    let shift = [diff.clone(), diff.clone(), r.clone()];
    tree.update(ctx, "`lft`=`lft`-?, `rgt`=`rgt`-?", "`lft`>?", &shift)
        .await?;
    tree.update(
        ctx,
        "`rgt`=`rgt`-?",
        "`lft`<? AND `rgt`>?",
        &[diff.clone(), l, r],
    )
    .await?;
    let offset = if let Some(parent) = parent {
        // Read again: the shift above can change the new parent.
        let (new_lft, new_rgt) = tree.lock(ctx, parent).await?;
        let (l, r) = (Value::Int(new_lft), Value::Int(new_rgt));
        let own = [diff.clone(), key(parent)];
        tree.update(ctx, "`rgt`=`rgt`+?", "`name`=?", &own).await?;
        let shift = [diff.clone(), diff.clone(), r.clone()];
        tree.update(ctx, "`lft`=`lft`+?, `rgt`=`rgt`+?", "`lft`>?", &shift)
            .await?;
        tree.update(ctx, "`rgt`=`rgt`+?", "`lft`<? AND `rgt`>?", &[diff, l, r])
            .await?;
        new_rgt - lft
    } else {
        tree.number(ctx, "MAX(`rgt`)", "1=1").await?.unwrap_or(0) + 1 - lft
    };
    let offset = Value::Int(offset);
    tree.update(
        ctx,
        "`lft`=-`lft`+?, `rgt`=-`rgt`+?",
        "`lft`<0",
        &[offset.clone(), offset],
    )
    .await
}

/// `validate_loop`: a node must not become a descendant of itself.
async fn validate_loop(
    ctx: &mut Ctx,
    tree: &Tree,
    name: &Value,
    lft: i64,
    rgt: i64,
) -> FrappeResult<()> {
    let params = [Value::Int(lft), Value::Int(rgt), name.clone()];
    let ancestor = "`lft`<=? AND `rgt`>=? AND `name`=?";
    if tree.any(ctx, ancestor, &params).await? {
        return Err(ctx.throw(
            ExcType::NestedSetRecursionError,
            "Item cannot be added to its own descendants",
        ));
    }
    Ok(())
}

/// `doc.reload()`: values and child rows from the DB overwrite those in memory; other attributes and flags stay.
async fn reload(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let (doctype, name) = (st.doc.doctype.clone(), name_of(st));
    let Some(loaded) = load::get_doc_by(ctx, &doctype, &name, false).await? else {
        return Err(load::not_found(ctx, &doctype, &pyval::cstr(&name)));
    };
    st.doc.fields.extend(loaded.doc.fields);
    st.doc.children.extend(loaded.doc.children);
    Ok(())
}

/// `after_insert`: User Permissions on this DocType include the descendants of a node, so their cache is dropped to let
/// the user open the new node.
async fn clear_user_permissions(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let f = &ctx.flags;
    if f.in_import || f.in_patch || f.in_migrate || f.in_install.is_some() {
        return Ok(());
    }
    let user = ctx.user.clone();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser Permission` WHERE `user`=? AND `allow`=? LIMIT 1",
        &[
            Value::from(user.as_str()),
            Value::from(st.doc.doctype.as_str()),
        ],
    )
    .await?;
    if !rows.is_empty() {
        crate::cache_keys::hdel(ctx, "user_permissions", &user).await?;
        karat_perm::cache::bypass(ctx);
    }
    Ok(())
}

/// `validate_ledger`: a node that has children must stay a group.
async fn validate_ledger(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.doc.get("is_group").is_none_or(pyval::truthy) {
        return Ok(());
    }
    let tree = Tree::of(st.meta(), &parent_field(st.meta()));
    let cond = format!("{}=? AND `docstatus`<>2", tree.parent);
    let name = name_of(st);
    if tree.any(ctx, &cond, &[key(&name)]).await? {
        let msg = format!(
            "{} {} cannot be a leaf node as it has children",
            st.doc.doctype,
            pyval::cstr(&name)
        );
        return Err(ctx.throw(ExcType::ValidationError, msg));
    }
    Ok(())
}

/// `on_trash`: reject a node that still has children, then detach it from its parent.
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let field = parent_field(st.meta());
    let tree = Tree::of(st.meta(), &field);
    let name = name_of(st);
    let cond = format!("{}=?", tree.parent);
    if tree.any(ctx, &cond, &[key(&name)]).await? {
        let msg = format!("Cannot delete {} as it has child nodes", pyval::cstr(&name));
        return Err(ctx.throw(ExcType::NestedSetChildExistsError, msg));
    }
    st.doc.set(field, Value::from(""));
    update_nsm(ctx, st).await
}

/// `rebuild_tree(doctype)`: `lft`/`rgt` are recomputed from the parent field, children ordered by name. Nodes that
/// cannot be reached from a root are not changed, as upstream. The table is read once and locked (upstream reads each
/// node without a lock), and only nodes whose numbers change are written.
pub async fn rebuild_tree(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.has_field("lft") || !meta.has_field("rgt") {
        let msg = format!("Rebuilding of tree is not supported for {}", bold(doctype));
        return Err(ctx.throw_with(MsgPrint::new(msg).title("Invalid Action").indicator("red")));
    }
    let tree = Tree::of(&meta, &parent_field(&meta));
    let sql = format!(
        "SELECT c.`name`, c.`lft`, c.`rgt`, p.`name` AS `up`, COALESCE(c.{0}, '')='' AS `root` \
         FROM {1} c LEFT JOIN {1} p ON p.`name`=c.{0} ORDER BY c.`name` ASC FOR UPDATE",
        tree.parent, tree.table
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[]).await?;
    let text = |v: Option<&Value>| v.filter(|v| !v.is_null()).map(pyval::cstr);
    let mut children: HashMap<String, Vec<usize>> = HashMap::new();
    let mut stack = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if int(row.get("root")) != 0 {
            stack.push((i, None));
        } else if let Some(up) = text(row.get("up")) {
            children.entry(up).or_default().push(i);
        }
    }
    stack.reverse();
    // Depth-first traversal without recursion: `None` = enter the node (`lft`), `Some(lft)` = leave it (`rgt`).
    let mut next = 1;
    while let Some((i, entered)) = stack.pop() {
        let Some(lft) = entered else {
            stack.push((i, Some(next)));
            let kids = text(rows[i].get("name")).and_then(|n| children.remove(&n));
            stack.extend(kids.into_iter().flatten().rev().map(|k| (k, None)));
            next += 1;
            continue;
        };
        if (int(rows[i].get("lft")), int(rows[i].get("rgt"))) != (lft, next) {
            let name = rows[i].get("name").cloned().unwrap_or(Value::Null);
            let params = [Value::Int(lft), Value::Int(next), name];
            tree.update(ctx, "`lft`=?, `rgt`=?", "`name`=?", &params)
                .await?;
        }
        next += 1;
    }
    Ok(())
}
