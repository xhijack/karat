//! Test app for a release upgrade. The feature `release-v2` builds the next release of the same app; its app files are
//! in `v1/` and `v2/`.

#[cfg(not(feature = "release-v2"))]
karat::app!(ReleaseProbe {
    title: "Release Probe",
    version: "0.1.0",
    plain: ["Probe Note", "Probe Note Item"],
});

#[cfg(feature = "release-v2")]
karat::app!(ReleaseProbe {
    title: "Release Probe",
    version: "0.2.0",
    plain: ["Probe Note", "Probe Note Item"],
    patches: {
        pre_model_sync: {},
        post_model_sync: {
            /// Notes with a large amount become high priority.
            "karat_release_probe.patches.v0_2.fill_priority" => patches::fill_priority,
        },
    },
});

#[cfg(feature = "release-v2")]
mod patches {
    use karat::{Ctx, FrappeResult, db};

    pub async fn fill_priority(ctx: &mut Ctx) -> FrappeResult<()> {
        let query = "UPDATE `tabProbe Note` SET `priority` = 'High' WHERE `amount` >= 10";
        db::execute(ctx, query, &[]).await?;
        Ok(())
    }
}
