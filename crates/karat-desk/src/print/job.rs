//! The work of the print render process (K-M6-94). All user-made templates are rendered and checked here, and
//! `templates/print_formats/standard.html` too, because it renders the HTML fields of documents.

use super::format_env::Snapshot;
use super::jinja::{self, Print};
use super::settings::Settings;
use super::style::{self, Style};
use super::{TRIGGER_PRINT, layout, on, text};
use crate::form::load as form_load;
use crate::search::translate::Translator;
use crate::www::env::template_apps;
use karat_core::markdown::{MARKDOWN_MARKER, MarkdownError, md_to_html};
use karat_core::render::syntax::{self, SyntaxError};
use karat_core::render::{self, Job, JobEntry, RenderError};
use karat_core::{
    AppFiles, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value,
    wire_struct,
};
use karat_doc::{AsDict, Metas, pyval};
use karat_http::ServerPaths;
use karat_perm::fields::MaskedNames;
use minijinja::context;
use minijinja::value::Serde;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// All the jobs of this module, for the child process.
pub const RENDER_JOBS: &[JobEntry] = &[
    JobEntry::of::<PrintJob>(),
    JobEntry::of::<LetterHeadJob>(),
    JobEntry::of::<TextJob>(),
];

/// Runs one job; an error inside it becomes a request error.
pub(super) async fn run<J, T>(ctx: &mut Ctx, job: J) -> FrappeResult<T>
where
    J: Job<Output = FrappeResult<T>>,
{
    let done = render::run(&files(ctx), job).await;
    done.unwrap_or_else(|e| Err(stopped(e))).map_err(|mut e| {
        ctx.absorb_pending_message(&mut e);
        e
    })
}

/// The syntax error of `html`.
pub(crate) async fn check_syntax(ctx: &Ctx, html: String) -> FrappeResult<Option<SyntaxError>> {
    let checked = syntax::check(&files(ctx), vec![html]).await;
    checked.map_err(stopped)
}

fn files(ctx: &Ctx) -> AppFiles {
    ServerPaths::of(ctx).map_or_else(|| AppFiles::new(""), |p| p.apps.clone())
}

fn stopped(e: RenderError) -> FrappeError {
    e.into_frappe(|| {
        thrown(
            ExcType::PrintFormatError,
            "Print format takes too long to render",
            "Print Format Error",
        )
    })
}

/// `frappe.throw(message, exc, title=title)` without `Ctx`.
fn thrown(exc: ExcType, message: &str, title: &str) -> FrappeError {
    let built = MsgPrint::new(message)
        .title(title)
        .raise(exc)
        .indicator("red")
        .build();
    FrappeError {
        exc_id: built.exc_id.clone(),
        pending_message: Some(Box::new(built)),
        ..FrappeError::new(exc, message)
    }
}

/// Site data that any template reads.
pub(super) struct SiteData {
    /// The app order for finding templates.
    pub apps: Vec<String>,
    pub user: String,
    pub tr: Translator,
    pub metas: Metas,
    pub snapshot: Snapshot,
}

wire_struct!(SiteData {
    apps,
    user,
    tr,
    metas,
    snapshot
});

impl SiteData {
    /// `docs`: the document, then all of its child rows.
    pub(super) async fn load(
        ctx: &mut Ctx,
        metas: Metas,
        docs: &[&Document],
    ) -> FrappeResult<Self> {
        let tr = Translator::load(ctx, "print").await?;
        Self::with(ctx, tr, metas, docs).await
    }

    async fn with(
        ctx: &mut Ctx,
        tr: Translator,
        metas: Metas,
        docs: &[&Document],
    ) -> FrappeResult<Self> {
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        Ok(Self {
            apps: template_apps(&installed),
            user: ctx.user.clone(),
            tr,
            snapshot: Snapshot::load(ctx, &metas, docs).await?,
            metas,
        })
    }
}

/// One print after all guards and masks: its HTML and css.
pub(super) struct PrintJob {
    pub site: SiteData,
    pub settings: Settings,
    pub style: Style,
    /// `None`: the format's template does not exist, only the css is built.
    pub body: Option<Body>,
    /// Also builds the css of the preview page.
    pub preview: bool,
}

wire_struct!(PrintJob {
    site,
    settings,
    style,
    body,
    preview
});

/// `get_rendered_template`.
pub(super) struct Body {
    pub doc: Document,
    pub masked: MaskedNames,
    pub access: Vec<Option<i64>>,
    pub head: Document,
    /// A custom Print Format, or `None` for the standard format.
    pub source: Option<String>,
    /// Document attributes from the Print Format.
    pub attrs: Vec<(String, Value)>,
    pub no_letterhead: Json,
    pub trigger_print: i64,
}

wire_struct!(Body {
    doc,
    masked,
    access,
    head,
    source,
    attrs,
    no_letterhead,
    trigger_print,
});

/// The result of [`PrintJob`]; the parent passes it on as it is.
pub(super) struct Printed {
    pub html: Option<String>,
    /// `get_print_style`.
    pub style: String,
    /// `get_preview_page_css`.
    pub page_style: String,
}

wire_struct!(Printed {
    html,
    style,
    page_style
});

impl Job for PrintJob {
    const NAME: &'static str = "print";
    type Output = FrappeResult<Printed>;

    fn run(self, files: AppFiles) -> FrappeResult<Printed> {
        let Self {
            site,
            settings,
            style,
            body,
            preview,
        } = self;
        let apps = site.apps.clone();
        let html = match body {
            Some(body) => Some(body.render(files.clone(), site, &settings)?),
            None => None,
        };
        let render = |name: &str, context| jinja::render_css(&files, &apps, name, context);
        let css = style::print_style(&settings, &style, false, |context| {
            render("templates/styles/standard.css", context)
        })?;
        let mut page_style = String::new();
        if preview {
            let html = html.as_deref().unwrap_or_default();
            let context = style::preview_context(&settings, style.format.as_ref(), &css, html)?;
            page_style = render("templates/print_formats/preview_page.css", context)?;
        }
        Ok(Printed {
            html,
            style: css,
            page_style,
        })
    }
}

impl Body {
    fn render(self, files: AppFiles, site: SiteData, settings: &Settings) -> FrappeResult<String> {
        let Self {
            mut doc,
            masked,
            head,
            ..
        } = self;
        check_letter_head(&head)?;
        let mut head_doc = minijinja::Value::UNDEFINED;
        if on(&head, "content") || on(&head, "footer") {
            let mut dict = karat_doc::as_dict(&doc, &site.metas, AsDict::default())?;
            form_load::restore_masked(&mut dict, &doc, &masked);
            head_doc = context! { doc => jinja::dict_value(&dict, &doc) };
        }
        for field in ["print_heading", "sub_heading"] {
            if !doc.fields.contains_key(field) {
                doc.set(field, Value::Null);
            }
        }
        for (attr, value) in self.attrs {
            doc.set(attr, value);
        }
        let meta = site.metas.parent.clone();
        convert_markdown(&mut doc, &meta)?;
        let layout = layout::make_layout(&mut doc, &meta, &self.access);
        let print = Print::new(files, site, doc, masked, self.access);
        let render = || {
            let top = letter_part(&print, &head, "content", "header_script", &head_doc)?;
            let bottom = letter_part(&print, &head, "footer", "footer_script", &head_doc)?;
            let context = context! {
                doc => print.doc_value(),
                meta => print.meta_value(),
                layout => jinja::layout_value(layout),
                no_letterhead => Serde(&self.no_letterhead),
                trigger_print => self.trigger_print,
                letter_head => top,
                footer => bottom,
                print_settings => jinja::dict_value(&settings.for_template(), &settings.saved),
            };
            match &self.source {
                None => print.render_standard(context),
                Some(html) => print.render_format(html, context),
            }
        };
        let mut html = render().map_err(|e| print.frappe_error(&e))?;
        if self.trigger_print != 0 {
            html.push_str(TRIGGER_PRINT);
        }
        Ok(html)
    }
}

/// What `render_template` rejects before the text is rendered. `name`: the template, for the log.
fn check_user_text(name: &str, source: &str) -> FrappeResult<()> {
    jinja::check_template(source)?;
    match syntax::syntax_error(source).filter(|e| e.is_certain) {
        None => Ok(()),
        Some(SyntaxError { line, message, .. }) => {
            // The cause is only in the log, it is not shown to anyone (DEV-99).
            tracing::error!(
                template = name,
                line,
                error = message,
                "Jinja Template Error"
            );
            Err(render_failed())
        }
    }
}

/// `utils/jinja.py:_throw_render_error` for a user who may not see tracebacks.
pub fn render_failed() -> FrappeError {
    thrown(
        ExcType::ValidationError,
        "There was an error while rendering this template.",
        "Jinja Template Error",
    )
}

/// A letterhead template that `render_template` rejects before it is rendered.
fn check_letter_head(head: &Document) -> FrappeResult<()> {
    let name = format!("Letter Head {}", text(head, "name"));
    for part in ["content", "footer"] {
        check_user_text(&name, &text(head, part))?;
    }
    Ok(())
}

/// Letter header or footer: the Jinja in `field`, then its css and script.
fn letter_part(
    print: &Arc<Print>,
    head: &Document,
    field: &str,
    script: &str,
    context: &minijinja::Value,
) -> Result<Option<String>, minijinja::Error> {
    let source = text(head, field);
    if source.is_empty() {
        // Empty text stays empty text; only NULL is printed as "None".
        return Ok(pyval::as_str(head.get(field).unwrap_or(&Value::Null)).map(str::to_owned));
    }
    let mut html = print.render_user(&source, context.clone())?;
    let css = text(head, "custom_css");
    if field == "content" && !css.is_empty() {
        html += &format!("\n\t\t\t<style>\n\t\t\t\t{css}\n\t\t\t</style>\n\t\t\t");
    }
    let script = text(head, script);
    if !script.is_empty() {
        html += &format!("\n\t\t\t\t<script>\n\t\t\t\t\t{script}\n\t\t\t\t</script>\n\t\t\t");
    }
    Ok(Some(html))
}

/// `md_to_html(value)`. A marker at the start of the text is an HTML comment for markdown2; elsewhere D-4
/// (S-DESK-09).
fn marked_to_html(value: &str) -> Result<String, MarkdownError> {
    // The replacement for the comment: a word that means nothing to markdown.
    const WORD: &str = "karatpenandamarkdown";
    let rest = value.strip_prefix(MARKDOWN_MARKER);
    let Some(rest) = rest.filter(|r| !r.starts_with([' ', '\t']) && !r.contains(WORD)) else {
        return md_to_html(value);
    };
    let html = md_to_html(&format!("{WORD}{rest}"))?;
    // Heading ids are made from the heading text, including that comment.
    if html.matches(WORD).count() != 1 {
        return md_to_html(value);
    }
    let html = html.replace(&format!("<p>{WORD}</p>"), WORD);
    Ok(html.replace(WORD, MARKDOWN_MARKER))
}

/// `convert_markdown(doc)`.
fn convert_markdown(doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    for df in meta
        .fields
        .iter()
        .filter(|df| df.fieldtype() == "Text Editor")
    {
        let field = df.fieldname().unwrap_or_default();
        let value = text(doc, field);
        if value.contains(MARKDOWN_MARKER) {
            let html = marked_to_html(&value)?;
            doc.set(field, Value::from(karat_core::html::sanitize_html(&html)?));
        }
    }
    Ok(())
}

/// `render_letterhead_for_print` after the letterhead has been read.
pub(super) struct LetterHeadJob {
    pub site: SiteData,
    pub head: Document,
    /// `doc` from the client.
    pub doc: Map<String, Json>,
}

wire_struct!(LetterHeadJob { site, head, doc });

impl Job for LetterHeadJob {
    const NAME: &'static str = "letterhead";
    type Output = FrappeResult<Json>;

    fn run(self, files: AppFiles) -> FrappeResult<Json> {
        let Self { site, head, doc } = self;
        check_letter_head(&head)?;
        let none = Document::new("Letter Head");
        let context = context! { doc => jinja::dict_value(&doc, &none) };
        let print = Print::new(files, site, none, MaskedNames::default(), Vec::new());
        let css = text(&head, "custom_css");
        let mut rendered = Map::new();
        for (key, field, css, script) in [
            ("header", "content", css.as_str(), "header_script"),
            ("footer", "footer", "", "footer_script"),
        ] {
            let source = text(&head, field);
            if source.is_empty() {
                continue;
            }
            let html = print
                .render_user(&source, context.clone())
                .map_err(|e| print.frappe_error(&e))?;
            let mut html = karat_core::html::soup::balanced(&html)?;
            for (tag, source) in [("style", css), ("script", &text(&head, script))] {
                if !source.is_empty() {
                    html += &format!("\n<{tag}>\n{source}\n</{tag}>\n");
                }
            }
            rendered.insert(key.to_owned(), Json::from(html));
        }
        Ok(Json::Object(rendered))
    }
}

/// `frappe.render_template(source, args)` for user-made text outside prints (Email Template, `raw_html`): the same
/// engine and list of forms as for prints, and all the texts in one child process. `name`: the template, for the
/// log. The difference from prints: `_()` returns its text, as in other email templates (DEV-69 d).
pub async fn render_texts<const N: usize>(
    ctx: &mut Ctx,
    name: &str,
    sources: [String; N],
    args: Map<String, Json>,
) -> FrappeResult<[String; N]> {
    render_translated(ctx, Translator::identity(), name, sources, args).await
}

/// [`render_texts`] whose `_()` reads the dictionary `tr`.
pub async fn render_translated<const N: usize>(
    ctx: &mut Ctx,
    tr: Translator,
    name: &str,
    sources: [String; N],
    args: Map<String, Json>,
) -> FrappeResult<[String; N]> {
    let metas = Metas::single(DocMeta::new(""));
    let site = SiteData::with(ctx, tr, metas, &[]).await?;
    let sources = sources.into();
    let job = TextJob {
        name: name.to_owned(),
        site,
        sources,
        args,
    };
    let done = render::run(&files(ctx), job).await;
    let texts = done.unwrap_or_else(|e| Err(e.into_frappe(render_failed)));
    let texts = texts.map_err(|mut e| {
        ctx.absorb_pending_message(&mut e);
        e
    })?;
    <[String; N]>::try_from(texts).map_err(|_| FrappeError::internal("number of render results"))
}

/// The job of [`render_translated`].
struct TextJob {
    name: String,
    site: SiteData,
    sources: Vec<String>,
    args: Map<String, Json>,
}

wire_struct!(TextJob {
    name,
    site,
    sources,
    args
});

impl Job for TextJob {
    const NAME: &'static str = "text";
    type Output = FrappeResult<Vec<String>>;

    fn run(self, files: AppFiles) -> FrappeResult<Vec<String>> {
        let args = self.args.iter().map(|(k, v)| (k.as_str(), Serde(v)));
        let context = minijinja::Value::from_pairs(args);
        let doc = Document::new("");
        let print = Print::new(files, self.site, doc, MaskedNames::default(), Vec::new());
        let render = |source: &String| {
            if source.is_empty() {
                return Ok(String::new());
            }
            check_user_text(&self.name, source)?;
            let rendered = print.render_user(source, context.clone());
            rendered.map_err(|e| print.frappe_error(&e))
        };
        self.sources.iter().map(render).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The result of `frappe.utils.md_to_html` (markdown2); `None` = D-4.
    #[test]
    fn markdown_marker() {
        for (source, expected) in [
            ("teks", Some("<p><!-- markdown -->teks</p>\n")),
            ("\nteks\nb", Some("<p><!-- markdown -->\nteks\nb</p>\n")),
            ("", Some("<!-- markdown -->\n")),
            ("\n\nteks", Some("<!-- markdown -->\n\n<p>teks</p>\n")),
            (
                "\n# Judul\nisi",
                Some("<!-- markdown -->\n\n<h1 id=\"judul\">Judul</h1>\n\n<p>isi</p>\n"),
            ),
            (
                "**a** _b_",
                Some("<p><!-- markdown --><strong>a</strong> <em>b</em></p>\n"),
            ),
            (
                "__a__\n\nb",
                Some("<p><!-- markdown --><strong>a</strong></p>\n\n<p>b</p>\n"),
            ),
            ("Judul\n===\n\nisi", None),
            (" \n\nteks", None),
            ("a<!-- markdown -->", None),
        ] {
            let html = marked_to_html(&format!("{MARKDOWN_MARKER}{source}"));
            assert_eq!(html.ok().as_deref(), expected, "{source:?}");
        }
        assert!(marked_to_html("teks <!-- markdown -->").is_err());
    }
}
