// Copyright (C) 2026-2027 Zexshia
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
// http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Sysfs node writes. Standard pattern: chmod 644 → write → lock 444.

use crate::profiles_bin::utils::logging::{log_debug, log_warn};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub fn chmod(path: &str, mode: u32) -> bool {
    if let Ok(metadata) = fs::metadata(path) {
        let mut perms = metadata.permissions();
        perms.set_mode(mode);
        match fs::set_permissions(path, perms) {
            Ok(()) => true,
            Err(e) => {
                log_debug(
                    "prop",
                    &format!("chmod failed path={} mode={:04o} errno={} {}", path, mode, e.raw_os_error().unwrap_or(-1), e),
                );
                false
            }
        }
    } else {
        false
    }
}

/// Nodes that some kernels compile as read-only workqueue/CPU parameters.
///
/// The file mode still says 0644 and chmod succeeds, but the write returns
/// EIO because the value was fixed at kernel build time. Attempting them on
/// every profile switch only fills the log with warnings, so they are skipped
/// before the chmod + write dance even starts.
const READ_ONLY_NODES: [&str; 4] = [
    "/sys/module/workqueue/parameters/power_efficient",
    "/sys/module/workqueue/parameters/disable_numa",
    "/sys/module/workqueue/parameters/ignore_unicore",
    "/sys/module/workqueue/parameters/disable_timer_migration",
];

fn is_read_only_node(path: &str) -> bool {
    READ_ONLY_NODES.iter().any(|n| *n == path)
}

pub fn write_unlock_core(value: &str, path_str: &str, lock: bool) {
    let path = Path::new(path_str);
    let parent_name = path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy();
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let pathname = if parent_name.is_empty() { file_name.into_owned() } else { format!("{}/{}", parent_name, file_name) };

    if !path.exists() { return; }

    // Kernel-fixed parameters: the write would fail with EIO no matter what
    // the mode says, so skip before touching the node at all.
    if is_read_only_node(path_str) {
        log_debug("prop", &format!("skip path=/{} reason=kernel_fixed", pathname));
        return;
    }

    // chmod may silently fail on nodes that the kernel keeps read-only (e.g.
    // scaling_governor on some Qualcomm kernels). In that case there is no
    // point attempting the write: it would only spam permission_denied. Skip
    // quietly instead of leaving the node locked in a half-applied state.
    if !chmod(path_str, 0o644) {
        log_debug("prop", &format!("skip path=/{} reason=read_only_node", pathname));
        return;
    }

    let val_with_newline = format!("{}\n", value);

    if let Err(e) = fs::write(path, val_with_newline) {
        log_warn(
            "prop",
            &format!("write failed path=/{} errno={} {}", pathname, e.raw_os_error().unwrap_or(-1), e),
        );
        // Do not re-lock on failure: the chmod above already succeeded, so the
        // node stays writable for the kernel/userspace instead of being frozen.
        return;
    }

    log_debug("prop", &format!("set path=/{} value={}", pathname, value));
    if lock { chmod(path_str, 0o444); }
}

pub fn write_unlock(value: &str, path_str: &str) {
    write_unlock_core(value, path_str, false);
}

pub fn write_lock(value: &str, path_str: &str) {
    write_unlock_core(value, path_str, true);
}
