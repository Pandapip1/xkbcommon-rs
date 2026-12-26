use crate::error::context::IncludePathAppendError;
use crate::xkb_context::{Context, ContextFlags};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use nix::sys::stat::Mode;
use nix::unistd::mkdtemp;

struct IncludeDirectory(PathBuf);

impl IncludeDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join("xkbcommon-include.XXXXXX");
        Self(mkdtemp(&path).unwrap())
    }
}

impl Drop for IncludeDirectory {
    fn drop(&mut self) {
        std::fs::remove_dir(&self.0).unwrap();
    }
}

#[test]
fn owner_only_include_directory_is_usable() {
    let directory = IncludeDirectory::new();
    fs::set_permissions(&directory.0, Permissions::from_mode(Mode::S_IRWXU.bits().into())).unwrap();
    let path = directory.0.to_str().unwrap();
    let mut context = Context::new(ContextFlags::NO_DEFAULT_INCLUDES).unwrap();

    context.include_path_append(path).unwrap();
    assert_eq!(context.num_include_paths(), 1);
    assert_eq!(context.include_path_get(0).map(String::as_str), Some(path));
}

#[test]
fn include_directory_requires_effective_read_and_search() {
    let directory = IncludeDirectory::new();
    let path = directory.0.to_str().unwrap();
    for (mode, readable, searchable) in
        [(Mode::S_IRUSR, true, false), (Mode::S_IXUSR, false, true)]
    {
        fs::set_permissions(path, Permissions::from_mode(mode.bits().into())).unwrap();
        let can_list = fs::read_dir(path).is_ok();
        let can_search = fs::metadata(directory.0.join(".")).is_ok();
        assert_eq!(
            (can_list, can_search),
            (readable, searchable),
            "Run this permission test as an unprivileged user"
        );
        let mut context = Context::new(ContextFlags::NO_DEFAULT_INCLUDES).unwrap();
        assert!(matches!(
            context.include_path_append(path),
            Err(IncludePathAppendError::NoEaccesForFile(_))
        ));
        assert_eq!(context.num_include_paths(), 0);
    }
}
