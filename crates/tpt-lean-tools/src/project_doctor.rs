// SPDX-License-Identifier: MIT OR Apache-2.0
//! Project health checks: toolchain, project marker, configuration, index, cache, language
//! server. `tpt-lean doctor` and the server's `project.doctor` both run these, so the two report
//! the same things. Failures are reported as data; the caller decides the exit status.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tpt_lean_adapter::{self as adapter, Command as LeanCommand};
use tpt_lean_core::dirs::{global_cache_dir, ProjectDirs};
use tpt_lean_core::policy::CancelToken;
use tpt_lean_core::project;
use tpt_lean_index::Index;

use crate::doctor::{doctor_extensions, CheckStatus};

/// One health check. `status` is `ok`, `warn`, `fail`, or `skipped`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectCheck {
    pub name: &'static str,
    pub status: &'static str,
    pub detail: String,
}

/// Run every project check for `root`. `config` is the outcome of loading the configuration.
pub fn project_checks(root: &Path, config: std::result::Result<(), String>) -> Vec<ProjectCheck> {
    let mut checks: Vec<ProjectCheck> = Vec::new();
    let tc = adapter::discover_toolchain();
    let cancel = CancelToken::new();
    let policy = adapter::lean_policy(10);
    // Probe from the project directory so that elan applies the project's pin.
    let installed = adapter::compat::installed_in(&tc, Some(root), &policy, &cancel).0;

    checks.push(match &tc.lean {
        Some(_) => match adapter::execute(&tc, &LeanCommand::LeanVersion, Some(root), &policy, &cancel) {
            Ok(r) => ProjectCheck {
                name: "lean",
                status: "ok",
                detail: adapter::parse_version(&r.output.stdout)
                    .unwrap_or_else(|| r.output.stdout.trim().to_string()),
            },
            Err(e) => ProjectCheck {
                name: "lean",
                status: "fail",
                detail: e.to_string(),
            },
        },
        None => ProjectCheck {
            name: "lean",
            status: "fail",
            detail: "lean not found on PATH or in ~/.elan/bin".into(),
        },
    });
    checks.push(match &tc.lake {
        Some(_) => match adapter::execute(&tc, &LeanCommand::LakeVersion, None, &policy, &cancel) {
            Ok(r) => ProjectCheck {
                name: "lake",
                status: "ok",
                detail: adapter::parse_version(&r.output.stdout)
                    .unwrap_or_else(|| r.output.stdout.trim().to_string()),
            },
            Err(e) => ProjectCheck {
                name: "lake",
                status: "fail",
                detail: e.to_string(),
            },
        },
        None => ProjectCheck {
            name: "lake",
            status: "fail",
            detail: "lake not found on PATH or in ~/.elan/bin".into(),
        },
    });

    match project::discover(root) {
        Ok(p) => {
            checks.push(ProjectCheck {
                name: "project",
                status: "ok",
                detail: format!("found {} at {}", p.marker, p.root.display()),
            });
            match p.toolchain {
                Some(t) => {
                    checks.push(ProjectCheck {
                        name: "toolchain",
                        status: "ok",
                        detail: format!("lean-toolchain pins {t}"),
                    });
                    checks.push(lean_compat_check(installed.as_deref(), Some(&t)));
                }
                None => checks.push(ProjectCheck {
                    name: "toolchain",
                    status: "warn",
                    detail: "no lean-toolchain file".into(),
                }),
            }
        }
        Err(_) => checks.push(ProjectCheck {
            name: "project",
            status: "warn",
            detail: format!("no project marker above {}", root.display()),
        }),
    }

    match &config {
        Ok(()) => checks.push(ProjectCheck {
            name: "config",
            status: "ok",
            detail: "configuration loads".into(),
        }),
        Err(e) => checks.push(ProjectCheck {
            name: "config",
            status: "fail",
            detail: e.clone(),
        }),
    }

    let dirs = ProjectDirs::new(root);
    match dirs.ensure() {
        Ok(()) => checks.push(ProjectCheck {
            name: "write",
            status: "ok",
            detail: format!("{} is writable", dirs.root.display()),
        }),
        Err(e) => checks.push(ProjectCheck {
            name: "write",
            status: "fail",
            detail: e.to_string(),
        }),
    }

    if dirs.index_db().exists() {
        match Index::open(&dirs.index_db()).and_then(|i| i.status()) {
            Ok(s) if s.integrity_ok => checks.push(ProjectCheck {
                name: "index",
                status: "ok",
                detail: format!("{} files, {} symbols", s.files, s.symbols),
            }),
            Ok(_) => checks.push(ProjectCheck {
                name: "index",
                status: "fail",
                detail: "integrity check failed; run `index clear` then `index scan`".into(),
            }),
            Err(e) => checks.push(ProjectCheck {
                name: "index",
                status: "fail",
                detail: e.to_string(),
            }),
        }
    } else {
        checks.push(ProjectCheck {
            name: "index",
            status: "warn",
            detail: "not built yet; run `tpt-lean index scan`".into(),
        });
    }

    let mathlib = root.join(".lake").join("packages").join("mathlib");
    checks.push(if mathlib.is_dir() {
        ProjectCheck {
            name: "mathlib",
            status: "ok",
            detail: "present in .lake/packages".into(),
        }
    } else {
        ProjectCheck {
            name: "mathlib",
            status: "warn",
            detail: "not present (only needed for Mathlib projects)".into(),
        }
    });

    match global_cache_dir() {
        Some(d) => checks.push(ProjectCheck {
            name: "cache_dir",
            status: "ok",
            detail: d.display().to_string(),
        }),
        None => checks.push(ProjectCheck {
            name: "cache_dir",
            status: "warn",
            detail: "no cache directory could be determined".into(),
        }),
    }

    checks.push(config_file_check(root));
    checks.push(sidecar_check(root, installed.as_deref()));

    for c in doctor_extensions(root) {
        let status = match c.status {
            CheckStatus::Ok => "ok",
            CheckStatus::Warn => "warn",
            CheckStatus::Fail => "fail",
            CheckStatus::Skipped => "skipped",
        };
        let detail = match &c.suggestion {
            Some(s) => format!("{} (suggestion: {s})", c.detail),
            None => c.detail.clone(),
        };
        checks.push(ProjectCheck {
            name: c.name,
            status,
            detail,
        });
    }
    checks
}

/// The Lean sidecar source directory, relative to a tpt-lean checkout.
pub const SIDECAR_SOURCE: &str = "lean/tpt-lean-sidecar";

/// Where `lake build` puts the sidecar executable for the default build directory.
pub fn built_sidecar_exe(root: &Path) -> PathBuf {
    root.join(SIDECAR_SOURCE)
        .join(".lake")
        .join("build")
        .join("bin")
        .join(format!("tpt_sidecar{}", std::env::consts::EXE_SUFFIX))
}

/// Whether the project has a configuration file. Without one the built-in defaults are used,
/// which is a valid setup, so this is a warning that `doctor --fix` can resolve.
fn config_file_check(root: &Path) -> ProjectCheck {
    let dirs = ProjectDirs::new(root);
    if root.join("tpt-lean.toml").is_file() || dirs.config().is_file() {
        ProjectCheck {
            name: "config-file",
            status: "ok",
            detail: "a configuration file is present".into(),
        }
    } else {
        ProjectCheck {
            name: "config-file",
            status: "warn",
            detail: "no configuration file; built-in defaults are in use".into(),
        }
    }
}

/// The Lean sidecar used by `index sidecar` and `goals --sidecar`. It comes from
/// `TPT_LEAN_SIDECAR`, or is built from `lean/tpt-lean-sidecar` when this is a checkout of the
/// tool itself.
fn sidecar_check(root: &Path, installed: Option<&str>) -> ProjectCheck {
    if let Some(p) = std::env::var_os("TPT_LEAN_SIDECAR").map(PathBuf::from) {
        return if p.is_file() {
            ProjectCheck {
                name: "sidecar",
                status: "ok",
                detail: format!("TPT_LEAN_SIDECAR is {}", p.display()),
            }
        } else {
            ProjectCheck {
                name: "sidecar",
                status: "fail",
                detail: format!("TPT_LEAN_SIDECAR points at a missing file: {}", p.display()),
            }
        };
    }
    if !root.join(SIDECAR_SOURCE).join("lakefile.lean").is_file() {
        return ProjectCheck {
            name: "sidecar",
            status: "skipped",
            detail: "no sidecar source in this project; set TPT_LEAN_SIDECAR to a built tpt_sidecar".into(),
        };
    }
    let exe = built_sidecar_exe(root);
    if exe.is_file() {
        // The built binary does not record its Lean version, so compare the sidecar's pin with
        // the Lean that is installed. A mismatch means the sidecar was built for another Lean.
        let pin = std::fs::read_to_string(root.join(SIDECAR_SOURCE).join("lean-toolchain"))
            .ok()
            .and_then(|t| adapter::compat::pinned_version(&t));
        match (pin, installed) {
            (Some(pin), Some(installed)) if pin != installed => ProjectCheck {
                name: "sidecar",
                status: "warn",
                detail: format!(
                    "built at {}, but the sidecar pins Lean {pin} and Lean {installed} is installed (fix: install Lean {pin} and run `lake -R build` in {SIDECAR_SOURCE})",
                    exe.display()
                ),
            },
            _ => ProjectCheck {
                name: "sidecar",
                status: "ok",
                detail: format!("built at {}", exe.display()),
            },
        }
    } else {
        ProjectCheck {
            name: "sidecar",
            status: "warn",
            detail: format!("{SIDECAR_SOURCE} is not built; doctor --fix builds it with lake build"),
        }
    }
}

/// Compare the installed Lean (probed from the project directory) with the project's
/// `lean-toolchain` pin and with the versions this release is tested against. A mismatch is a
/// warning, not a failure: the tools still run. Each warning names the fix.
///
/// Pure on purpose: `installed` is the version already read, `pinned_file` the file's text.
fn lean_compat_check(installed: Option<&str>, pinned_file: Option<&str>) -> ProjectCheck {
    let Some(installed) = installed else {
        return ProjectCheck {
            name: "lean-version",
            status: "warn",
            detail: "could not read the installed Lean version (fix: run `elan show` and check that lean is on PATH)".into(),
        };
    };
    let mut notes: Vec<String> = Vec::new();
    let pin_text = pinned_file.map(str::trim).unwrap_or("");
    if let Some(pinned) = pinned_file.and_then(adapter::compat::pinned_version) {
        if pinned != installed {
            notes.push(format!(
                "lean on PATH is {installed} but lean-toolchain pins {pinned} (fix: run `elan toolchain install {pin_text}` and run tpt-lean inside the project, so elan applies the pin; or change lean-toolchain to match the installed version)"
            ));
        }
    }
    let tested = adapter::compat::TESTED_LEAN_VERSIONS.join(", ");
    match adapter::compat::classify(installed) {
        adapter::compat::Compatibility::Tested => {}
        adapter::compat::Compatibility::Newer => notes.push(format!(
            "{installed} is newer than the tested versions ({tested}); output may differ"
        )),
        adapter::compat::Compatibility::Older => notes.push(format!(
            "{installed} is older than the tested versions ({tested}); output may differ"
        )),
        adapter::compat::Compatibility::Between | adapter::compat::Compatibility::Unknown => {
            notes.push(format!("{installed} is not a tested version ({tested})"));
        }
    }
    if notes.is_empty() {
        ProjectCheck {
            name: "lean-version",
            status: "ok",
            detail: format!("{installed} is a tested version and matches the pin"),
        }
    } else {
        ProjectCheck {
            name: "lean-version",
            status: "warn",
            detail: notes.join("; "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_tested_pin_is_ok() {
        let c = lean_compat_check(Some("4.36.0"), Some("leanprover/lean4:v4.36.0\n"));
        assert_eq!(c.status, "ok", "{c:?}");
    }

    #[test]
    fn mismatch_names_the_fix() {
        let c = lean_compat_check(Some("4.35.0"), Some("leanprover/lean4:v4.36.0"));
        assert_eq!(c.status, "warn");
        assert!(c.detail.contains("pins 4.36.0"), "{}", c.detail);
        assert!(
            c.detail
                .contains("elan toolchain install leanprover/lean4:v4.36.0"),
            "{}",
            c.detail
        );
    }

    #[test]
    fn channel_pin_is_not_compared() {
        let c = lean_compat_check(Some("4.36.0"), Some("leanprover/lean4:stable"));
        assert_eq!(c.status, "ok", "{c:?}");
    }

    #[test]
    fn untested_newer_version_warns_without_pin() {
        let c = lean_compat_check(Some("4.37.0"), None);
        assert_eq!(c.status, "warn");
        assert!(c.detail.contains("newer"), "{}", c.detail);
    }

    #[test]
    fn unreadable_version_warns_with_a_fix() {
        let c = lean_compat_check(None, Some("leanprover/lean4:v4.36.0"));
        assert_eq!(c.status, "warn");
        assert!(c.detail.contains("fix:"), "{}", c.detail);
    }
}
