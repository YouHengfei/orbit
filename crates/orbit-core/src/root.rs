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
fn eq_ignore_case_os(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(windows)]
fn eq_ignore_case_component(a: Component<'_>, b: Component<'_>) -> bool {
    match (a, b) {
        (Component::RootDir, Component::RootDir) => true,
        (Component::Normal(x), Component::Normal(y)) => eq_ignore_case_os(x, y),
        _ => a == b,
    }
}

/// Returns `true` when `short` looks like a Windows 8.3 short filename (e.g. `ADMINI~1`,
/// `RUNNER~1`, `PROGRA~1`) corresponding to `long` (e.g. `Administrator`, `runneradmin`).
#[cfg(any(windows, test))]
fn is_windows_short_name_for(long: &str, short: &str) -> bool {
    if short.len() > 12 || !short.is_ascii() {
        return false;
    }
    let Some((prefix, rest)) = short.split_once('~') else {
        return false;
    };
    if prefix.is_empty() || rest.is_empty() {
        return false;
    }
    let digits = rest.split('.').next().unwrap_or("");
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let long_stem: String = long
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .collect();
    let long_lower = long_stem.to_ascii_lowercase();
    let prefix_lower = prefix.to_ascii_lowercase();
    long_lower.starts_with(&prefix_lower)
}

#[cfg(windows)]
fn same_windows_volume(a: std::path::Prefix<'_>, b: std::path::Prefix<'_>) -> bool {
    use std::path::Prefix;

    match (a, b) {
        (Prefix::VerbatimDisk(x), Prefix::Disk(y))
        | (Prefix::Disk(x), Prefix::VerbatimDisk(y))
        | (Prefix::VerbatimDisk(x), Prefix::VerbatimDisk(y))
        | (Prefix::Disk(x), Prefix::Disk(y)) => x.eq_ignore_ascii_case(&y),
        (Prefix::VerbatimUNC(s, x), Prefix::UNC(t, y))
        | (Prefix::UNC(s, x), Prefix::VerbatimUNC(t, y))
        | (Prefix::VerbatimUNC(s, x), Prefix::VerbatimUNC(t, y))
        | (Prefix::UNC(s, x), Prefix::UNC(t, y)) => {
            eq_ignore_case_os(s, t) && eq_ignore_case_os(x, y)
        }
        _ => false,
    }
}

#[cfg(windows)]
fn matches_verbatim_root(canonical: &Path, expanded: &Path) -> bool {
    // Windows canonicalize adds a verbatim prefix and normalizes NTFS letter casing.
    // Allow prefix/casing differences while keeping volume/share and every directory
    // component identical (rejecting symlinks/junctions to different paths).
    let mut actual = canonical.components();
    let mut input = expanded.components();
    let (Some(Component::Prefix(a)), Some(Component::Prefix(b))) = (actual.next(), input.next())
    else {
        return false;
    };
    if !same_windows_volume(a.kind(), b.kind()) {
        return false;
    }
    let actual_rest: Vec<Component<'_>> = actual.collect();
    let input_rest: Vec<Component<'_>> = input.collect();
    actual_rest.len() == input_rest.len()
        && actual_rest
            .into_iter()
            .zip(input_rest)
            .all(|(x, y)| eq_ignore_case_component(x, y))
}

#[cfg(windows)]
fn matches_windows_short_name_root(canonical: &Path, expanded: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    let mut actual = canonical.components();
    let mut input = expanded.components();
    let (Some(Component::Prefix(a)), Some(Component::Prefix(b))) = (actual.next(), input.next())
    else {
        return false;
    };
    if !same_windows_volume(a.kind(), b.kind()) {
        return false;
    }
    let actual_rest: Vec<Component<'_>> = actual.collect();
    let input_rest: Vec<Component<'_>> = input.collect();
    if actual_rest.len() != input_rest.len() {
        return false;
    }
    let mut saw_short = false;
    for (x, y) in actual_rest.into_iter().zip(input_rest) {
        if eq_ignore_case_component(x, y) {
            continue;
        }
        match (x, y) {
            (Component::Normal(long_os), Component::Normal(short_os)) => {
                let long_s = long_os.to_string_lossy();
                let short_s = short_os.to_string_lossy();
                if !is_windows_short_name_for(&long_s, &short_s) {
                    return false;
                }
                saw_short = true;
            }
            _ => return false,
        }
    }
    if !saw_short {
        return false;
    }
    // Verify no ancestor of `expanded` is a symlink, junction, or mount point.
    for ancestor in expanded.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(ancestor) else {
            return false;
        };
        if meta.file_type().is_symlink()
            || !meta.is_dir()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        {
            return false;
        }
    }
    true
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
    let matches = matches
        || matches_verbatim_root(&canonical, &expanded)
        || matches_windows_short_name_root(&canonical, &expanded);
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

    #[test]
    fn recognizes_windows_short_names_and_rejects_unrelated_names() {
        assert!(is_windows_short_name_for("Administrator", "ADMINI~1"));
        assert!(is_windows_short_name_for("runneradmin", "RUNNER~1"));
        assert!(is_windows_short_name_for("Program Files", "PROGRA~1"));
        assert!(!is_windows_short_name_for("real_dir", "link"));
        assert!(!is_windows_short_name_for("real_dir", "OTHER~1"));
        assert!(!is_windows_short_name_for("real_dir", "REAL~abc"));
    }

    #[cfg(windows)]
    #[test]
    fn only_windows_prefix_and_case_may_differ() {
        let disk = Path::new(r"\\?\C:\Work\Repo");
        assert!(matches_verbatim_root(disk, Path::new("C:/Work/Repo")));
        assert!(matches_verbatim_root(disk, Path::new("c:/work/repo")));
        assert!(matches_verbatim_root(disk, Path::new(r"\\?\c:\work\repo")));
        assert!(!matches_verbatim_root(disk, Path::new(r"D:\Work\Repo")));
        assert!(!matches_verbatim_root(disk, Path::new(r"C:\link\Repo")));
        let unc = Path::new(r"\\?\UNC\Host\Share\Repo");
        assert!(matches_verbatim_root(unc, Path::new(r"\\host\share\repo")));
        assert!(!matches_verbatim_root(unc, Path::new(r"\\host\other\repo")));
    }
}
