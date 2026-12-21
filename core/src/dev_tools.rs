//! Developer toolchain & runtimes scanner, and storage cleaner.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevRuntimeInfo {
    pub id: String,
    pub name: String,
    pub category: String,
    pub version: String,
    pub path: String,
    pub status: String,
    pub description: String,
    pub extra_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanCategory {
    pub id: String,
    pub title: String,
    pub description: String,
    pub size_bytes: u64,
    pub safe_to_clean: bool,
    pub command: Vec<String>,
    pub requires_root: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerSummary {
    pub categories: Vec<CleanCategory>,
    pub total_safe_bytes: u64,
}

pub fn scan_dev_runtimes() -> Vec<DevRuntimeInfo> {
    let mut runtimes = Vec::new();

    // 1. Node.js & Package Managers
    if let Ok(node_path) = which::which("node") {
        let ver = crate::cmd::run("node", &["--version"])
            .map(|r| r.stdout.trim().to_string())
            .unwrap_or_else(|_| "Installed".into());

        let mut extras = Vec::new();
        if which::which("npm").is_ok() {
            if let Ok(r) = crate::cmd::run("npm", &["--version"]) {
                extras.push(format!("npm {}", r.stdout.trim()));
            }
        }
        if which::which("pnpm").is_ok() {
            if let Ok(r) = crate::cmd::run("pnpm", &["--version"]) {
                extras.push(format!("pnpm {}", r.stdout.trim()));
            }
        }
        if which::which("bun").is_ok() {
            if let Ok(r) = crate::cmd::run("bun", &["--version"]) {
                extras.push(format!("bun {}", r.stdout.trim()));
            }
        }

        runtimes.push(DevRuntimeInfo {
            id: "runtime:node".into(),
            name: "Node.js".into(),
            category: "JavaScript / TypeScript".into(),
            version: ver,
            path: node_path.to_string_lossy().to_string(),
            status: "Active Runtime".into(),
            description: "High-performance JavaScript runtime built on Chrome's V8 engine.".into(),
            extra_versions: extras,
        });
    }

    // 2. Python Ecosystem
    if let Ok(py_path) = which::which("python3") {
        let ver = crate::cmd::run("python3", &["--version"])
            .map(|r| r.stdout.trim().to_string())
            .unwrap_or_else(|_| "Python 3".into());

        let mut extras = Vec::new();
        if which::which("pip").is_ok() {
            if let Ok(r) = crate::cmd::run("pip", &["--version"]) {
                extras.push(format!(
                    "pip {}",
                    r.stdout.trim().split_whitespace().nth(1).unwrap_or("")
                ));
            }
        }
        if which::which("pipx").is_ok() {
            if let Ok(r) = crate::cmd::run("pipx", &["--version"]) {
                extras.push(format!("pipx {}", r.stdout.trim()));
            }
        }

        runtimes.push(DevRuntimeInfo {
            id: "runtime:python".into(),
            name: "Python".into(),
            category: "Python Ecosystem".into(),
            version: ver,
            path: py_path.to_string_lossy().to_string(),
            status: "Active Runtime".into(),
            description: "General-purpose high-level programming language.".into(),
            extra_versions: extras,
        });
    }

    // 3. Java & Multiple JDKs
    let mut jdks = Vec::new();
    let default_java = which::which("java").ok();
    let default_ver = if default_java.is_some() {
        crate::cmd::run("java", &["-version"])
            .map(|r| {
                let first = r.stderr.lines().next().unwrap_or("").trim().to_string();
                if first.is_empty() {
                    r.stdout.lines().next().unwrap_or("").trim().to_string()
                } else {
                    first
                }
            })
            .unwrap_or_else(|_| "Java Runtime".into())
    } else {
        String::new()
    };

    // Scan standard Java directories: /usr/lib/jvm, /opt, ~/.jdks, ~/.jdk-*
    let mut check_dirs = vec![PathBuf::from("/usr/lib/jvm"), PathBuf::from("/opt")];
    if let Ok(home) = std::env::var("HOME") {
        let home_p = PathBuf::from(home);
        check_dirs.push(home_p.join(".jdks"));
        if let Ok(entries) = std::fs::read_dir(&home_p) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if (name.starts_with(".jdk") || name.starts_with(".java")) && entry.path().is_dir()
                {
                    check_dirs.push(entry.path());
                }
            }
        }
    }

    // Read runtime metadata without executing every binary found under /opt or HOME.
    let mut seen = std::collections::BTreeSet::new();
    for dir in check_dirs {
        let mut paths = vec![dir.clone()];
        if let Ok(entries) = std::fs::read_dir(dir) {
            paths.extend(entries.flatten().map(|entry| entry.path()));
        }
        for path in paths {
            if !path.join("bin/java").is_file() {
                continue;
            }
            let Ok(path) = path.canonicalize() else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let release = std::fs::read_to_string(path.join("release")).unwrap_or_default();
            let version = release
                .lines()
                .find_map(|l| l.strip_prefix("JAVA_VERSION="))
                .unwrap_or("")
                .trim_matches('"');
            let kind = if path.join("bin/javac").exists() {
                "JDK"
            } else {
                "JRE"
            };
            jdks.push(format!("{kind} {version} ({})", path.display()));
        }
    }
    if default_java.is_some() || !jdks.is_empty() {
        runtimes.push(DevRuntimeInfo {
            id: "runtime:java".into(),
            name: "Java / OpenJDK".into(),
            category: "Java Virtual Machine (JVM)".into(),
            version: if !default_ver.is_empty() {
                default_ver
            } else {
                "Multiple JDKs installed".into()
            },
            path: default_java
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "Multiple paths".into()),
            status: "Active SDK".into(),
            description: "Java Development Kit (JDK) & Java Runtime Environment (JRE).".into(),
            extra_versions: jdks,
        });
    }

    // 4. Rust / Cargo
    if let Ok(cargo_path) = which::which("cargo") {
        let ver = crate::cmd::run("cargo", &["--version"])
            .map(|r| r.stdout.trim().to_string())
            .unwrap_or_else(|_| "Cargo".into());

        runtimes.push(DevRuntimeInfo {
            id: "runtime:rust".into(),
            name: "Rust & Cargo".into(),
            category: "Systems Programming".into(),
            version: ver,
            path: cargo_path.to_string_lossy().to_string(),
            status: "Active Toolchain".into(),
            description: "A language empowering everyone to build reliable and efficient software."
                .into(),
            extra_versions: Vec::new(),
        });
    }

    // 5. Docker
    if let Ok(docker_path) = which::which("docker") {
        let ver = crate::cmd::run("docker", &["--version"])
            .map(|r| r.stdout.trim().to_string())
            .unwrap_or_else(|_| "Docker".into());

        let is_running = crate::cmd::run("systemctl", &["is-active", "docker"])
            .map(|r| r.stdout.trim() == "active")
            .unwrap_or(false);

        runtimes.push(DevRuntimeInfo {
            id: "runtime:docker".into(),
            name: "Docker".into(),
            category: "Containers & DevOps".into(),
            version: ver,
            path: docker_path.to_string_lossy().to_string(),
            status: if is_running {
                "Daemon Running".into()
            } else {
                "Daemon Stopped".into()
            },
            description: "Build, share, and run modern applications with containers.".into(),
            extra_versions: Vec::new(),
        });
    }

    // 6. Git
    if let Ok(git_path) = which::which("git") {
        let ver = crate::cmd::run("git", &["--version"])
            .map(|r| r.stdout.trim().to_string())
            .unwrap_or_else(|_| "Git".into());

        runtimes.push(DevRuntimeInfo {
            id: "runtime:git".into(),
            name: "Git".into(),
            category: "Version Control".into(),
            version: ver,
            path: git_path.to_string_lossy().to_string(),
            status: "Installed".into(),
            description: "Fast, scalable, distributed revision control system.".into(),
            extra_versions: Vec::new(),
        });
    }

    // 7. C/C++ GCC
    if let Ok(gcc_path) = which::which("gcc") {
        let ver = crate::cmd::run("gcc", &["--version"])
            .map(|r| r.stdout.lines().next().unwrap_or("").trim().to_string())
            .unwrap_or_else(|_| "GCC".into());

        runtimes.push(DevRuntimeInfo {
            id: "runtime:gcc".into(),
            name: "GCC (C/C++)".into(),
            category: "Compilers".into(),
            version: ver,
            path: gcc_path.to_string_lossy().to_string(),
            status: "Installed".into(),
            description: "The GNU Compiler Collection.".into(),
            extra_versions: Vec::new(),
        });
    }

    runtimes
}

fn dir_size_recursive(path: &Path) -> u64 {
    if path.is_symlink() {
        return 0;
    }
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_symlink() {
                continue;
            }
            if p.is_dir() {
                total += dir_size_recursive(&p);
            } else if let Ok(meta) = p.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

pub fn scan_storage_cleaner() -> CleanerSummary {
    let mut categories = Vec::new();
    let mut total_safe = 0;

    // 1. APT Package Archives Cache (/var/cache/apt/archives)
    let apt_cache_path = Path::new("/var/cache/apt/archives");
    let apt_size = dir_size_recursive(apt_cache_path);
    if apt_size > 0 {
        total_safe += apt_size;
        categories.push(CleanCategory {
            id: "clean:apt_cache".into(),
            title: "Ubuntu downloads".into(),
            description: "Cached .deb installer files stored in /var/cache/apt/archives after downloads. Safe to clean.".into(),
            size_bytes: apt_size,
            safe_to_clean: true,
            command: vec!["apt-get".into(), "clean".into()],
            requires_root: true,
        });
    }

    // 2. User Thumbnail Cache (~/.cache/thumbnails)
    if let Ok(home) = std::env::var("HOME") {
        let thumb_path = PathBuf::from(home.clone()).join(".cache/thumbnails");
        let thumb_size = dir_size_recursive(&thumb_path);
        if thumb_size > 0 {
            total_safe += thumb_size;
            categories.push(CleanCategory {
                id: "clean:thumbnails".into(),
                title: "File previews".into(),
                description: "Cached preview images generated by file managers. Regenerates automatically on demand.".into(),
                size_bytes: thumb_size,
                safe_to_clean: true,
                command: vec!["rm".into(), "-rf".into(), thumb_path.to_string_lossy().to_string()],
                requires_root: false,
            });
        }

        // 3. NPM Cache (~/.npm/_cacache)
        let npm_cache_path = PathBuf::from(home.clone()).join(".npm/_cacache");
        let npm_size = dir_size_recursive(&npm_cache_path);
        if npm_size > 0 && crate::cmd::have("npm") {
            total_safe += npm_size;
            categories.push(CleanCategory {
                id: "clean:npm_cache".into(),
                title: "npm downloads".into(),
                description: "Tarball and index cache for Node package manager in ~/.npm/_cacache."
                    .into(),
                size_bytes: npm_size,
                safe_to_clean: true,
                command: vec![
                    "npm".into(),
                    "cache".into(),
                    "clean".into(),
                    "--force".into(),
                ],
                requires_root: false,
            });
        }

        // 4. Cargo Registry Cache (~/.cargo/registry/cache)
        let cargo_cache_path = PathBuf::from(home).join(".cargo/registry/cache");
        let cargo_size = dir_size_recursive(&cargo_cache_path);
        if cargo_size > 0 {
            total_safe += cargo_size;
            categories.push(CleanCategory {
                id: "clean:cargo_cache".into(),
                title: "Cargo downloads".into(),
                description:
                    "Downloaded crate archives in ~/.cargo/registry/cache. Safe to remove.".into(),
                size_bytes: cargo_size,
                safe_to_clean: true,
                command: vec![
                    "rm".into(),
                    "-rf".into(),
                    cargo_cache_path.to_string_lossy().to_string(),
                ],
                requires_root: false,
            });
        }
    }

    CleanerSummary {
        categories,
        total_safe_bytes: total_safe,
    }
}
