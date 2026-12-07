// SPDX-FileCopyrightText: 2026 Alexey Zhokhov
// SPDX-License-Identifier: Apache-2.0

#[cfg(test)]
mod tests {
    use crate::app::{App, HostCmd, Route};
    use crate::fixtures::{Scenario, world_for};

    #[test]
    fn file_menu_ends_with_quit_jackin_after_separator_on_host_routes() {
        let world = world_for(Scenario::AccountsMixed);
        let shortcut = if cfg!(target_os = "macos") {
            "Cmd+Q"
        } else {
            "Ctrl+Q"
        };
        for route in [
            Route::Usage,
            Route::Manager,
            Route::Accounts,
            Route::Roles,
            Route::Doctor,
        ] {
            let menus = App::build_host_menu(route, &world);
            let items = menus.items(0);
            let last = items.last().expect("file menu items");
            assert_eq!(last.item.label, "Quit jackin", "route {route:?}");
            assert_eq!(last.shortcut.as_deref(), Some(shortcut), "route {route:?}");
            assert!(
                items[items.len() - 2].separator_after,
                "route {route:?}: separator before Quit"
            );
            assert_eq!(
                menus.get(0, items.len() - 1),
                Some(HostCmd::Quit),
                "route {route:?}"
            );
        }
    }
}
