use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::OrbitError;

pub const ROOT_INDEX: &str = "ORBIT.md";
pub const STATE_DIR: &str = ".orbit";

/// Resolve the canonical Orbit coordination root.
///
/// Priority:
/// 1. Explicit `--root` path
/// 2. `ORBIT_TARGET_ROOT` environment variable (if non-empty)
/// 3. Nearest ancestor of `cwd` containing `ORBIT.md` or `.orbit/` (supports non-Git folders!)
/// 4. `git -C <cwd> rev-parse --path-format=absolute --git-common-dir` (handles linked worktrees)
pub fn resolve_root(
    explicit_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<PathBuf, OrbitError> {
    if let Some(root) = explicit_root {
        return validate_canonical_root(root);
    }
    if let Ok(env_root) = std::env::var("ORBIT_TARGET_ROOT") {
        let trimmed = env_root.trim();
        if !trimmed.is_empty() {
            return validate_canonical_root(Path::new(trimmed));
        }
    }

    let base = match cwd {
        Some(p) => p.to_path_buf(),
        None => std::env::current_dir()
            .map_err(|e| OrbitError::invalid(format!("cannot determine cwd: {e}")))?,
    };
    let abs_base = fs::canonicalize(&base)
        .map_err(|e| OrbitError::invalid(format!("invalid working directory: {e}")))?;

    // Check Git common dir first when inside a linked worktree so we never bind to
    // a linked worktree copy instead of the canonical Git common root.
    if let Some(git_root) = detect_git_common_root(&abs_base)? {
        if git_root.join(ROOT_INDEX).is_file() || git_root.join(STATE_DIR).is_dir() {
            return validate_canonical_root(&git_root);
        }
        // If Git common root doesn't have Orbit yet, still check if an ancestor inside
        // or above has an explicit non-Git Orbit root; otherwise return git_root.
        if let Some(ancestor) = find_orbit_ancestor(&abs_base) {
            return validate_canonical_root(&ancestor);
        }
        return validate_canonical_root(&git_root);
    }

    // Non-Git workspace fallback: walk ancestors for ORBIT.md or .orbit/.
    if let Some(ancestor) = find_orbit_ancestor(&abs_base) {
        return validate_canonical_root(&ancestor);
    }

    Err(OrbitError::invalid(
        "not inside an Orbit workspace or Git worktree; run 'orbit init' in this directory first or pass --root <path>",
    ))
}

fn find_orbit_ancestor(start: &Path) -> Option<PathBuf> {
    for ancestor in start.ancestors() {
        let index = ancestor.join(ROOT_INDEX);
        let state = ancestor.join(STATE_DIR);
        if index.is_file() || state.is_dir() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

fn detect_git_common_root(base: &Path) -> Result<Option<PathBuf>, OrbitError> {
    let output = match Command::new("git")
        .arg("-C")
        .arg(base)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
    {
        Ok(out) => out,
        Err(_) => return Ok(None),
    };
    if !output.status.success() {
        return Ok(None);
    }
    let common_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if common_str.is_empty() {
        return Ok(None);
    }
    let common = PathBuf::from(common_str);
    if common.file_name().and_then(|s| s.to_str()) != Some(".git") {
        return Ok(None);
    }
    let parent = common
        .parent()
        .ok_or_else(|| OrbitError::invalid("cannot infer workspace root from Git common dir"))?;
    let resolved = fs::canonicalize(parent)
        .map_err(|e| OrbitError::invalid(format!("cannot canonicalize Git root: {e}")))?;
    Ok(Some(resolved))
}

/// Strip Windows verbatim prefixes (`\\?\C:\...` -> `C:\...`, `\\?\UNC\s\sh` -> `\\s\sh`)
/// so stored trust/config entries and cross-tool comparisons stay consistent across ordinary
/// and `fs::canonicalize()`-returned Windows paths. No-op on Unix paths.
pub fn strip_windows_verbatim_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

#[cfg(windows)]
fn matches_verbatim_root(canonical: &Path, expanded: &Path) -> bool {
    use std::path::Prefix;

    // Windows canonicalize adds a verbatim prefix. Only allow that change,
    // keeping the volume/share and every directory component identical.
    let mut actual = canonical.components();
    let mut input = expanded.components();
    let (Some(Component::Prefix(a)), Some(Component::Prefix(b))) = (actual.next(), input.next())
    else {
        return false;
    };
    let same_volume = match (a.kind(), b.kind()) {
        (Prefix::VerbatimDisk(x), Prefix::Disk(y)) => x == y,
        (Prefix::VerbatimUNC(s, x), Prefix::UNC(t, y)) => s == t && x == y,
        _ => false,
    };
    same_volume && actual.eq(input)
}

/// Validate that `root` is a real, canonical directory with no symlink segments.
pub fn validate_canonical_root(root: &Path) -> Result<PathBuf, OrbitError> {
    let expanded = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir()?.join(root)
    };

    // Reject dot segments (`..` or `.`) explicitly matching `coord_lib/store.py`.
    for comp in expanded.components() {
        if matches!(comp, Component::ParentDir | Component::CurDir) {
            return Err(OrbitError::invalid(
                "use the real canonical root, without symlinks or dot segments",
            ));
        }
    }

    let canonical = fs::canonicalize(&expanded).map_err(|_| {
        OrbitError::invalid("coordination root and its parents must be real directories")
    })?;

    let matches = canonical == expanded;
    #[cfg(windows)]
    let matches = matches || matches_verbatim_root(&canonical, &expanded);
    if !matches {
        return Err(OrbitError::invalid(
            "use the real canonical root, without symlinks or dot segments",
        ));
    }

    let meta = fs::symlink_metadata(&canonical)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(OrbitError::invalid(
            "coordination root and its parents must be real directories",
        ));
    }

    for ancestor in canonical.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let ameta = fs::symlink_metadata(ancestor)?;
        if ameta.file_type().is_symlink() || !ameta.is_dir() {
            return Err(OrbitError::invalid(
                "coordination root and its parents must be real directories",
            ));
        }
    }

    Ok(canonical)
}

/// Safely resolve a relative path inside `root`, rejecting `..`, absolute paths,
/// symlinks, cross-mount jumps (Unix), and hardlinked regular files (Unix).
pub fn safe_relative_path(
    root: &Path,
    relative: &str,
    create_parents: bool,
) -> Result<PathBuf, OrbitError> {
    let rel = Path::new(relative);
    if rel.is_absolute() {
        return Err(OrbitError::invalid("unsafe relative path"));
    }
    let parts: Vec<&std::ffi::OsStr> = rel
        .components()
        .map(|c| match c {
            Component::Normal(p) => Ok(p),
            _ => Err(OrbitError::invalid("unsafe relative path")),
        })
        .collect::<Result<_, _>>()?;
    if parts.is_empty() {
        return Err(OrbitError::invalid("unsafe relative path"));
    }

    #[cfg(unix)]
    let root_dev = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(root)?.dev()
    };

    let mut current = root.to_path_buf();
    for (idx, part) in parts.iter().enumerate() {
        current.push(part);
        let is_last = idx + 1 == parts.len();
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(OrbitError::invalid(
                        "symlink destinations and parents are not supported",
                    ));
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if meta.dev() != root_dev {
                        return Err(OrbitError::invalid(
                            "coordination paths cannot cross mounts",
                        ));
                    }
                    if is_last && (!meta.is_file() || meta.nlink() != 1) {
                        return Err(OrbitError::invalid(
                            "target must be a regular, non-hardlinked file",
                        ));
                    }
                }
                if !is_last && !meta.is_dir() {
                    return Err(OrbitError::invalid("non-directory parent"));
                }
                #[cfg(not(unix))]
                if is_last && !meta.is_file() {
                    return Err(OrbitError::invalid(
                        "target must be a regular, non-hardlinked file",
                    ));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                if create_parents && !is_last {
                    fs::create_dir(&current)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&current, fs::Permissions::from_mode(0o700));
                    }
                }
            }
            Err(err) => return Err(OrbitError::from(err)),
        }
    }

    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("orbit-root-test-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        fs::canonicalize(dir).unwrap()
    }

    #[test]
    fn resolves_non_git_ancestor_root() {
        let base = temp_dir("nongit");
        fs::write(base.join(ROOT_INDEX), "# ORBIT\n").unwrap();
        let nested = base.join("docs").join("sub");
        fs::create_dir_all(&nested).unwrap();

        let resolved = resolve_root(None, Some(&nested)).unwrap();
        assert_eq!(resolved, base);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_dot_segments_in_explicit_root() {
        let base = temp_dir("dotseg");
        // PathBuf::join normalizes away ".." on Windows verbatim paths.
        let mut bad = base.join("sub").into_os_string();
        bad.push(std::path::MAIN_SEPARATOR_STR);
        bad.push("..");
        let err = validate_canonical_root(Path::new(&bad)).unwrap_err();
        assert_eq!(err.code, 2);

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn accepts_normal_windows_root_and_returns_canonical_path() {
        let base = temp_dir("windows");
        // Strip the verbatim prefix directly from `base` rather than using raw
        // `std::env::temp_dir()`, which may use an 8.3 short name (e.g. RUNNER~1) on CI.
        let base_str = base.to_string_lossy();
        let plain = strip_windows_verbatim_prefix(&base_str);
        assert_ne!(
            plain,
            base_str.as_ref(),
            "expected verbatim prefix on Windows"
        );
        let input = PathBuf::from(&plain);
        assert_eq!(validate_canonical_root(&input).unwrap(), base);
        assert_eq!(validate_canonical_root(&base).unwrap(), base);
        fs::remove_dir(base).unwrap();
    }

    #[test]
    fn strips_windows_verbatim_prefixes_cleanly() {
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\Users\alice\repo"),
            r"C:\Users\alice\repo"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\server\share\repo"),
            r"\\server\share\repo"
        );
        assert_eq!(
            strip_windows_verbatim_prefix("/Users/alice/repo"),
            "/Users/alice/repo"
        );
    }

    #[cfg(windows)]
    #[test]
    fn only_windows_prefix_may_differ() {
        let disk = Path::new(r"\\?\C:\work\repo");
        assert!(matches_verbatim_root(disk, Path::new("C:/work/repo")));
        assert!(!matches_verbatim_root(disk, Path::new(r"D:\work\repo")));
        assert!(!matches_verbatim_root(disk, Path::new(r"C:\link\repo")));
        let unc = Path::new(r"\\?\UNC\host\share\repo");
        assert!(matches_verbatim_root(unc, Path::new(r"\\host\share\repo")));
        assert!(!matches_verbatim_root(unc, Path::new(r"\\host\other\repo")));
    }
}
