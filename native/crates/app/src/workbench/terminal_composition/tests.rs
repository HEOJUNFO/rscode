use std::path::Path;
use std::time::Instant;

use gpui::{Entity, EntityInputHandler, TestAppContext, VisualTestContext};

use super::super::Workbench;
use crate::terminal::Recording;

/// A workbench whose one terminal has the focus and records what is typed into it.
fn focused_terminal(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let themes = exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap();
    let theme = crate::theme::load_theme(&[themes], "Dark Modern").unwrap();
    let (workbench, cx) = cx.add_window_view(|_, cx| Workbench::new(theme, app_root.clone(), None, crate::languages::Languages::new(&[]), crate::default_settings(), crate::host_sync::HostSync::new(std::sync::mpsc::channel().0), cx));
    cx.update(|window, _| window.activate_window());
    workbench.update_in(cx, |workbench, window, cx| workbench.execute_command("workbench.action.terminal.new", Vec::new(), window, cx));
    cx.run_until_parked();
    workbench.update(cx, |workbench, _| workbench.terminal_view.active_instance_mut().unwrap().recording = Some(Recording { events: Vec::new(), last_event: Instant::now() }));
    (workbench, cx)
}

/// The input the terminal took since `focused_terminal`, one entry per write to the shell.
fn typed(workbench: &Entity<Workbench>, cx: &mut VisualTestContext) -> Vec<String> {
    workbench.update(cx, |workbench, _| {
        let events = &workbench.terminal_view.active_instance_mut().unwrap().recording.as_ref().unwrap().events;
        events.iter().filter(|event| event["type"] == "input").map(|event| event["data"].as_str().unwrap().to_owned()).collect()
    })
}

fn compose(workbench: &Entity<Workbench>, text: &str, cx: &mut VisualTestContext) {
    workbench.update_in(cx, |workbench, window, cx| workbench.replace_and_mark_text_in_range(None, text, None, window, cx));
    cx.run_until_parked();
}

/// rscode#417: Korean 2-Set composes 한 as ㅎ, 하, 한 and then commits it. The shell gets the syllable, not the
/// jamo, and until then the composition view shows it over the cursor's cell.
#[gpui::test]
fn a_composed_syllable_reaches_the_shell_once_committed(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    for composed in ["\u{314E}", "\u{D558}", "\u{D55C}"] {
        compose(&workbench, composed, cx);
    }
    assert_eq!(workbench.update_in(cx, |workbench, window, cx| workbench.marked_text_range(window, cx)), Some(0..1));
    assert!(typed(&workbench, cx).is_empty());
    let view = cx.debug_bounds("terminal-composition-view").expect("the composition view shows");
    let cell = workbench.read_with(cx, |workbench, _| workbench.terminal_composition_bounds()).expect("the cursor is in the viewport");
    assert_eq!((view.origin, view.size.height), (cell.origin, cell.size.height));

    workbench.update_in(cx, |workbench, window, cx| workbench.replace_text_in_range(None, "\u{D55C}", window, cx));
    cx.run_until_parked();
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
    assert_eq!(workbench.update_in(cx, |workbench, window, cx| workbench.marked_text_range(window, cx)), None);
    assert!(cx.debug_bounds("terminal-composition-view").is_none());
}

/// The focused pane registers the window's input handler: without one the platform runs no composition and every
/// key types its own character. During a composition a key is the input method's, and what it inserts is typed
/// once. With no composition a key is the terminal's (`terminal_key`) and is not typed again as text input.
#[gpui::test]
fn the_focused_terminal_takes_the_platform_text_input(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    compose(&workbench, "\u{314E}", cx);
    // The test platform's input method: the key's character, inserted through the window's input handler.
    cx.simulate_keystrokes("a");
    assert_eq!(typed(&workbench, cx), ["a"]);
    assert!(!workbench.read_with(cx, |workbench, _| workbench.terminal_composing()));

    cx.simulate_keystrokes("b");
    assert_eq!(typed(&workbench, cx), ["a", "b"]);
}

/// The composition is the focused terminal's: an empty one from the input method cancels it, and one left when the
/// focus goes elsewhere does not stay to keep the keys from the keybindings.
#[gpui::test]
fn a_composition_ends_when_cancelled_or_when_the_terminal_loses_the_focus(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    compose(&workbench, "\u{314E}", cx);
    compose(&workbench, "", cx);
    assert!(!workbench.read_with(cx, |workbench, _| workbench.terminal_composing()));

    compose(&workbench, "\u{314E}", cx);
    workbench.update_in(cx, |workbench, window, cx| window.focus(&workbench.editor_focus, cx));
    cx.run_until_parked();
    assert!(!workbench.read_with(cx, |workbench, _| workbench.terminal_composing()));
    assert!(typed(&workbench, cx).is_empty());
}
