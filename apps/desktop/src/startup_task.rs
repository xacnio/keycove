// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! "Start with Windows" for the Microsoft Store package: its startup task (scripts/msix). The registry's
//! Run entry would name a folder that changes with every update.

use keycove_i18n::t;
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::core::{HSTRING, Result};

/// The TaskId in scripts/msix/AppxManifest.template.xml.
const TASK: &str = "KeycoveStartup";

/// On a thread of its own: waiting for Windows' answer could block the window's.
fn away<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|scope| scope.spawn(work).join().ok())
}

fn task() -> Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from(TASK))?.get()
}

fn is_on(state: StartupTaskState) -> bool {
    matches!(state, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy)
}

pub fn enabled() -> bool {
    away(|| task().and_then(|task| task.State())).is_some_and(|state| state.is_ok_and(is_on))
}

pub fn set(on: bool) -> std::result::Result<(), String> {
    let state = away(|| {
        let task = task()?;
        if on { task.RequestEnableAsync()?.get() } else { task.Disable().and_then(|()| task.State()) }
    });
    match state {
        Some(Ok(state)) if is_on(state) == on => Ok(()),
        // Once switched off there, only the user can switch it on again.
        Some(Ok(_)) => Err(t("Change this in Windows Settings › Apps › Startup").into()),
        Some(Err(error)) => Err(error.message()),
        None => Err(t("Not supported on this system").into()),
    }
}

/// Windows started this copy at sign-in: a startup task passes no arguments.
pub fn started_this() -> bool {
    crate::platform::package_family().is_some()
        && away(|| AppInstance::GetActivatedEventArgs().and_then(|event| event.Kind()))
            .is_some_and(|kind| kind.is_ok_and(|kind| kind == ActivationKind::StartupTask))
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_the_package_manifest() {
        let manifest = include_str!("../../../scripts/msix/AppxManifest.template.xml");
        assert!(manifest.contains(&format!("TaskId=\"{}\"", super::TASK)));
        assert!(manifest.contains(&format!("Alias=\"{}\"", keycove_bridge::pipe::HOST_EXE)));
    }

    #[test]
    fn outside_a_package_there_is_no_task() {
        assert!(!super::started_this() && !super::enabled());
        assert!(super::set(true).is_err());
    }
}
