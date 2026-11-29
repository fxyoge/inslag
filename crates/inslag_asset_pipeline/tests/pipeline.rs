use inslag_asset_pipeline::*;
use serde::Serialize;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Serialize)]
struct Source {
    value: String,
    file: Option<PathBuf>,
    extra: Option<PathBuf>,
    fail: bool,
    #[serde(skip)]
    calls: Arc<AtomicUsize>,
}
impl Operation for Source {
    type Output = Bytes;
    fn sources(&self) -> Vec<PathBuf> {
        self.file.iter().cloned().collect()
    }
    fn execute(&self, ctx: &Context<'_>) -> Result<Bytes> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err(invalid("deliberate failure"));
        }
        let mut value = self.value.as_bytes().to_vec();
        if let Some(path) = &self.file {
            value.extend(fs::read(ctx.source(path)?)?);
        }
        if let Some(path) = &self.extra {
            value.extend(fs::read(ctx.source(path)?)?);
        }
        Ok(Bytes(value))
    }
}
#[derive(Serialize)]
struct Same {
    input: Asset<Bytes>,
    setting: u32,
}
impl Operation for Same {
    type Output = Bytes;
    fn dependencies(&self) -> Vec<Dependency> {
        vec![self.input.dependency()]
    }
    fn execute(&self, ctx: &Context<'_>) -> Result<Bytes> {
        let _ = ctx.input(&self.input)?;
        Ok(Bytes(b"same".to_vec()))
    }
}

fn source(value: &str, calls: &Arc<AtomicUsize>) -> Asset<Bytes> {
    Asset::new(Source {
        value: value.into(),
        file: None,
        extra: None,
        fail: false,
        calls: calls.clone(),
    })
}

#[test]
fn lazy_warm_cache_check_without_cache_and_missing_output_recovery() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let _unused = source("unused", &calls);
    let pipeline = || -> Result<Pipeline> {
        let mut p = Pipeline::new(root.path())?;
        p.export("one.txt", source("one", &calls))?;
        Ok(p)
    };
    assert_eq!(pipeline()?.generate()?.executed, 1);
    let file = root.path().join("assets/generated/one.txt");
    let before = fs::metadata(&file)?.modified()?;
    assert_eq!(pipeline()?.generate()?.executed, 0);
    assert_eq!(before, fs::metadata(&file)?.modified()?);
    fs::remove_file(&file)?;
    assert!(pipeline()?.check().is_err());
    assert_eq!(pipeline()?.generate()?.executed, 0);
    assert!(file.exists());
    fs::remove_dir_all(root.path().join("target"))?;
    pipeline()?.check()?;
    assert!(!root.path().join("target").exists());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn declared_and_discovered_sources_invalidate_and_reverts_reuse() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("input"), "a")?;
    fs::write(root.path().join("linked"), "b")?;
    let calls = Arc::new(AtomicUsize::new(0));
    let pipeline = || -> Result<Pipeline> {
        let mut p = Pipeline::new(root.path())?;
        p.export(
            "result",
            Asset::new(Source {
                value: String::new(),
                file: Some("input".into()),
                extra: Some("linked".into()),
                fail: false,
                calls: calls.clone(),
            }),
        )?;
        Ok(p)
    };
    assert_eq!(pipeline()?.generate()?.executed, 1);
    fs::write(root.path().join("linked"), "c")?;
    assert!(pipeline()?.check().is_err());
    assert_eq!(pipeline()?.generate()?.executed, 1);
    fs::write(root.path().join("linked"), "b")?;
    assert_eq!(pipeline()?.generate()?.executed, 0);
    fs::write(root.path().join("input"), "d")?;
    assert!(pipeline()?.check().is_err());
    assert_eq!(pipeline()?.generate()?.executed, 1);
    Ok(())
}

#[test]
fn identical_results_stop_downstream_invalidation_and_exports_are_strict() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    for (value, expected) in [("a", 3), ("b", 2)] {
        let source = source(value, &calls);
        let same = Asset::new(Same {
            input: source,
            setting: 1,
        });
        let end = Asset::new(Same {
            input: same,
            setting: 2,
        });
        let mut p = Pipeline::new(root.path())?;
        p.export("result", end)?;
        assert_eq!(p.generate()?.executed, expected);
    }
    let mut p = Pipeline::new(root.path())?;
    p.export("different", source("a", &calls))?;
    assert!(p.check().is_err());
    Ok(())
}

#[test]
fn failed_generation_preserves_published_assets_and_unmanaged_files() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let mut p = Pipeline::new(root.path())?;
    p.export("good", source("original", &calls))?;
    p.generate()?;
    let dir = root.path().join("assets/generated");
    fs::write(dir.join("authored"), "hands off")?;
    let mut p = Pipeline::new(root.path())?;
    p.export("good", source("changed", &calls))?;
    p.export(
        "failure",
        Asset::new(Source {
            value: String::new(),
            file: None,
            extra: None,
            fail: true,
            calls: calls.clone(),
        }),
    )?;
    assert!(p.generate().is_err());
    assert_eq!(fs::read_to_string(dir.join("good"))?, "original");
    let mut p = Pipeline::new(root.path())?;
    p.export("authored", source("replacement", &calls))?;
    assert!(p.generate().is_err());
    Pipeline::new(root.path())?.generate()?;
    assert!(!dir.join("good").exists());
    assert_eq!(fs::read_to_string(dir.join("authored"))?, "hands off");
    Ok(())
}

#[test]
fn unsafe_duplicate_and_prefix_paths_fail() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let mut p = Pipeline::new(root.path())?;
    for path in ["", "../outside", "/absolute", ".inslag-assets.json"] {
        assert!(p.export(path, source("x", &calls)).is_err());
    }
    p.export("one", source("x", &calls))?;
    assert!(p.export("one", source("x", &calls)).is_err());
    assert!(p.export("one/two", source("x", &calls)).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn publication_refuses_root_and_nested_symlinks() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join("assets"))?;
    let elsewhere = tempfile::tempdir()?;
    std::os::unix::fs::symlink(elsewhere.path(), root.path().join("assets/generated"))?;
    let calls = Arc::new(AtomicUsize::new(0));
    let mut p = Pipeline::new(root.path())?;
    p.export("result", source("x", &calls))?;
    assert!(p.generate().is_err());
    assert!(!elsewhere.path().join("result").exists());
    Ok(())
}

#[derive(Serialize)]
struct Discover;
impl Operation for Discover {
    type Output = Bytes;
    fn sources(&self) -> Vec<PathBuf> {
        vec!["input".into()]
    }
    fn execute(&self, ctx: &Context<'_>) -> Result<Bytes> {
        let name = fs::read_to_string(ctx.source("input")?)?;
        Ok(Bytes(if name.is_empty() {
            vec![]
        } else {
            fs::read(ctx.source(name)?)?
        }))
    }
}

#[test]
fn removed_discovered_inputs_can_be_regenerated_and_are_not_retained() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("input"), "linked")?;
    fs::write(root.path().join("linked"), "data")?;
    let pipeline = || -> Result<Pipeline> {
        let mut p = Pipeline::new(root.path())?;
        p.export("result", Asset::new(Discover))?;
        Ok(p)
    };
    pipeline()?.generate()?;
    fs::write(root.path().join("input"), "")?;
    fs::remove_file(root.path().join("linked"))?;
    assert!(pipeline()?.check().is_err());
    assert_eq!(pipeline()?.generate()?.executed, 1);
    pipeline()?.check()?;
    assert_eq!(pipeline()?.generate()?.executed, 0);
    Ok(())
}

#[derive(Serialize)]
struct Undeclared {
    input: Asset<Bytes>,
}
impl Operation for Undeclared {
    type Output = Bytes;
    fn execute(&self, ctx: &Context<'_>) -> Result<Bytes> {
        Ok(Bytes(ctx.input(&self.input)?.0.clone()))
    }
}

#[test]
fn even_already_evaluated_inputs_must_be_declared() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let input = source("first", &calls);
    let mut p = Pipeline::new(root.path())?;
    p.export("first", input.clone())?;
    p.export("undeclared", Asset::new(Undeclared { input }))?;
    assert!(
        p.generate()
            .unwrap_err()
            .to_string()
            .contains("undeclared dependency")
    );
    Ok(())
}

#[test]
fn corrupt_cache_is_repaired_without_changing_valid_outputs() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let pipeline = || -> Result<Pipeline> {
        let mut p = Pipeline::new(root.path())?;
        p.export("result", source("data", &calls))?;
        Ok(p)
    };
    pipeline()?.generate()?;
    let values = root.path().join("target/inslag-assets/values");
    let entry = fs::read_dir(values)?
        .next()
        .unwrap()?
        .path()
        .join("value.bin");
    fs::write(entry, "corrupt")?;
    pipeline()?.check()?;
    let report = pipeline()?.generate()?;
    assert_eq!(report.executed, 1);
    assert_eq!(report.written, 0);
    Ok(())
}

#[test]
fn cargo_and_processor_sources_do_not_invalidate_assets() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let pipeline = || -> Result<Pipeline> {
        let mut pipeline = Pipeline::new(root.path())?;
        pipeline.export("result", source("data", &calls))?;
        Ok(pipeline)
    };
    fs::write(root.path().join("Cargo.lock"), "version=4\n")?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[dependencies]\ncodec='1'\n",
    )?;
    fs::create_dir(root.path().join("src"))?;
    fs::write(root.path().join("src/lib.rs"), "fn process() {}")?;
    pipeline()?.generate()?;
    fs::write(root.path().join("Cargo.lock"), "not parsed by the pipeline")?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[dependencies]\ncodec='2'\n",
    )?;
    fs::write(root.path().join("src/lib.rs"), "fn changed() {}")?;
    pipeline()?.check()?;
    assert_eq!(pipeline()?.generate()?.executed, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn old_receipts_require_generation_but_still_own_their_exports() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let pipeline = || -> Result<Pipeline> {
        let mut pipeline = Pipeline::new(root.path())?;
        pipeline.export("result", source("data", &calls))?;
        Ok(pipeline)
    };
    pipeline()?.generate()?;
    let path = root.path().join("assets/generated/.inslag-assets.json");
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    manifest["version"] = 2.into();
    fs::write(&path, serde_json::to_vec(&manifest)?)?;
    fs::remove_dir_all(root.path().join("target/inslag-assets"))?;
    assert!(pipeline()?.check().is_err());
    let report = pipeline()?.generate()?;
    assert_eq!(report.executed, 1);
    assert_eq!(report.written, 0);
    pipeline()?.check()
}

#[derive(Serialize)]
struct Count(u32);
impl Operation for Count {
    type Output = Bytes;

    fn execute(&self, ctx: &Context<'_>) -> Result<Bytes> {
        let mut count = ctx.run_state::<u32>();
        *count += 1;
        Ok(Bytes(count.to_string().into_bytes()))
    }
}

#[test]
fn operations_share_run_state_only_within_one_generation() -> Result<()> {
    let root = tempfile::tempdir()?;
    let pipeline = || -> Result<Pipeline> {
        let mut pipeline = Pipeline::new(root.path())?;
        pipeline.export("first", Asset::new(Count(0)))?;
        pipeline.export("second", Asset::new(Count(1)))?;
        Ok(pipeline)
    };
    let published = root.path().join("assets/generated");
    for _ in 0..2 {
        assert_eq!(pipeline()?.generate()?.executed, 2);
        assert_eq!(fs::read(published.join("first"))?, b"1");
        assert_eq!(fs::read(published.join("second"))?, b"2");
        fs::remove_dir_all(root.path().join("target/inslag-assets"))?;
        pipeline()?.check()?;
    }
    Ok(())
}
