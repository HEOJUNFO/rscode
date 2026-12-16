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

/// What the input method inserts, in place of `range` of the text it inserted before or at the cursor.
#[cfg(target_os = "macos")]
fn insert(workbench: &Entity<Workbench>, range: Option<std::ops::Range<usize>>, text: &str, cx: &mut VisualTestContext) {
    workbench.update_in(cx, |workbench, window, cx| workbench.replace_text_in_range(range, text, window, cx));
    cx.run_until_parked();
}

/// The text before the cursor as the input method reads it back, with the cursor.
#[cfg(target_os = "macos")]
fn read_back(workbench: &Entity<Workbench>, cx: &mut VisualTestContext) -> (Option<String>, std::ops::Range<usize>) {
    workbench.update_in(cx, |workbench, window, cx| {
        let cursor = workbench.selected_text_range(false, window, cx).expect("the terminal has a cursor").range;
        (workbench.text_for_range(0..cursor.end, &mut None, window, cx), cursor)
    })
}

/// rscode#417 as the macOS Korean input method types 한글 and Enter into a GPUI window (Korean 2-Set, macOS 26.6):
/// it marks nothing, inserts each syllable and replaces it by range as the keys come, reading it back in between.
/// The shell gets each syllable once, when the next one or a key follows, and the Enter after it.
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_syllable_the_input_method_inserts_and_replaces_is_typed_once(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    insert(&workbench, None, "\u{314E}", cx);
    assert_eq!(read_back(&workbench, cx), (Some("\u{314E}".into()), 1..1));
    insert(&workbench, Some(0..1), "\u{D558}", cx);
    insert(&workbench, Some(0..1), "\u{D55C}", cx);
    assert_eq!(read_back(&workbench, cx), (Some("\u{D55C}".into()), 1..1));
    assert!(typed(&workbench, cx).is_empty());
    assert_eq!(workbench.update_in(cx, |workbench, window, cx| workbench.marked_text_range(window, cx)), None);
    let view = cx.debug_bounds("terminal-composition-view").expect("the composition view shows");
    let cell = workbench.read_with(cx, |workbench, _| workbench.terminal_composition_bounds()).expect("the cursor is in the viewport");
    assert_eq!((view.origin, view.size.height), (cell.origin, cell.size.height));

    // ㄱ ends 한 and begins the next syllable, which the input method finds after it.
    insert(&workbench, Some(0..1), "\u{D55C}", cx);
    insert(&workbench, None, "\u{3131}", cx);
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
    assert_eq!(read_back(&workbench, cx), (Some("\u{D55C}\u{3131}".into()), 2..2));
    insert(&workbench, Some(1..2), "\u{ADF8}", cx);
    insert(&workbench, Some(1..2), "\u{AE00}", cx);
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);

    // The input method has no marked text to end: the key is the terminal's, and ends the composition first.
    cx.simulate_keystrokes("enter");
    assert_eq!(typed(&workbench, cx), ["\u{D55C}", "\u{AE00}", "\r"]);
    assert!(cx.debug_bounds("terminal-composition-view").is_none());
    assert_eq!(read_back(&workbench, cx), (None, 0..0));
}

/// A key ends the composition without the input method knowing, as the key was the terminal's. The input method
/// still holds the syllable, and when its input source is left and selected again it inserts the syllable once
/// more in place of itself. That text is typed already (Korean 2-Set, macOS 26.6: 한글, Enter, another input
/// source and back, ㅎ sent `글` to the shell a second time, ahead of the new syllable).
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_syllable_a_key_ended_is_not_typed_again_when_the_input_method_inserts_it_once_more(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    insert(&workbench, None, "\u{D55C}", cx);
    insert(&workbench, Some(0..1), "\u{D55C}", cx);
    insert(&workbench, None, "\u{3131}", cx);
    insert(&workbench, Some(1..2), "\u{AE00}", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(typed(&workbench, cx), ["\u{D55C}", "\u{AE00}", "\r"]);

    insert(&workbench, Some(1..2), "\u{AE00}", cx);
    assert!(cx.debug_bounds("terminal-composition-view").is_none());
    assert_eq!(read_back(&workbench, cx), (None, 0..0));
    // The next syllable begins with nothing before it.
    insert(&workbench, None, "\u{314E}", cx);
    assert_eq!(typed(&workbench, cx), ["\u{D55C}", "\u{AE00}", "\r"]);
    assert_eq!(read_back(&workbench, cx), (Some("\u{314E}".into()), 1..1));

    // Only the syllable the key ended is taken so: other text in place of a range the terminal does not hold is typed.
    cx.simulate_keystrokes("enter");
    insert(&workbench, Some(0..1), "\u{AE00}", cx);
    insert(&workbench, None, " ", cx);
    assert_eq!(typed(&workbench, cx), ["\u{D55C}", "\u{AE00}", "\r", "\u{314E}", "\r", "\u{AE00} "]);
}

/// Text the input method inserts without composing is typed at once: a space ends the syllable before it, and a
/// digit follows with nothing held back.
#[cfg(target_os = "macos")]
#[gpui::test]
fn text_inserted_without_composing_is_typed_at_once(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    insert(&workbench, None, "\u{AE00}", cx);
    insert(&workbench, None, " ", cx);
    assert_eq!(typed(&workbench, cx), ["\u{AE00} "]);
    insert(&workbench, None, "1", cx);
    assert_eq!(typed(&workbench, cx), ["\u{AE00} ", "1"]);
    assert!(cx.debug_bounds("terminal-composition-view").is_none());
    // The input method goes on from where its text ends.
    assert_eq!(read_back(&workbench, cx), (Some("\u{AE00} 1".into()), 3..3));
}

/// The syllable the input method inserted is typed when the terminal loses the focus, as the textarea's
/// composition ends on blur: the input method does not insert it again.
#[cfg(target_os = "macos")]
#[gpui::test]
fn an_inserted_syllable_is_typed_when_the_terminal_loses_the_focus(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    insert(&workbench, None, "\u{D55C}", cx);
    assert!(typed(&workbench, cx).is_empty());
    workbench.update_in(cx, |workbench, window, cx| window.focus(&workbench.editor_focus, cx));
    cx.run_until_parked();
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
}

/// An input method that marks the text it composes (`setMarkedText`): 한 as ㅎ, 하, 한, which it then commits. The shell gets the syllable, not the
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
/// Linux registers `terminal_view/ime.rs` instead, which has its own tests.
#[cfg(not(target_os = "linux"))]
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

/// The panes of a split share the focus, so a pane does not lose it when another becomes the active one, as its
/// textarea does in xterm.js. The composition stays with the pane it began in: its view shows there, and what the
/// input method commits goes to that pane's shell.
#[gpui::test]
fn a_composition_stays_with_the_pane_it_began_in(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    let first = workbench.read_with(cx, |workbench, _| workbench.terminal_view.active_instance_id().unwrap());
    workbench.update_in(cx, |workbench, window, cx| workbench.execute_command("workbench.action.terminal.split", Vec::new(), window, cx));
    cx.run_until_parked();
    let second = workbench.read_with(cx, |workbench, _| workbench.terminal_view.active_instance_id().unwrap());
    assert_ne!(first, second);
    workbench.update(cx, |workbench, _| workbench.terminal_view.active_instance_mut().unwrap().recording = Some(Recording { events: Vec::new(), last_event: Instant::now() }));
    workbench.update(cx, |workbench, _| workbench.terminal_view.set_active(first));
    compose(&workbench, "\u{D55C}", cx);

    // A click on the other pane (`terminal_mouse_down`).
    workbench.update(cx, |workbench, _| workbench.terminal_view.set_active(second));
    cx.run_until_parked();
    let shows = workbench.read_with(cx, |workbench, _| [first, second].map(|id| workbench.terminal_composition_view(id).is_some()));
    assert_eq!(shows, [true, false]);
    workbench.update_in(cx, |workbench, window, cx| workbench.replace_text_in_range(None, "\u{D55C}", window, cx));
    cx.run_until_parked();
    assert!(typed(&workbench, cx).is_empty(), "the active pane was not typed into");
    workbench.update(cx, |workbench, _| workbench.terminal_view.set_active(first));
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
}

/// The same for text the input method inserted: what follows it once another pane is the active one (its tab
/// clicked) is that pane's, and the syllable held back goes to the shell of the pane it was typed in.
#[cfg(target_os = "macos")]
#[gpui::test]
fn text_inserted_after_another_pane_became_active_is_that_panes(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    let first = workbench.read_with(cx, |workbench, _| workbench.terminal_view.active_instance_id().unwrap());
    workbench.update_in(cx, |workbench, window, cx| workbench.execute_command("workbench.action.terminal.split", Vec::new(), window, cx));
    cx.run_until_parked();
    workbench.update(cx, |workbench, _| workbench.terminal_view.active_instance_mut().unwrap().recording = Some(Recording { events: Vec::new(), last_event: Instant::now() }));
    let second = workbench.read_with(cx, |workbench, _| workbench.terminal_view.active_instance_id().unwrap());
    workbench.update(cx, |workbench, _| workbench.terminal_view.set_active(first));
    insert(&workbench, None, "\u{D55C}", cx);

    workbench.update(cx, |workbench, _| workbench.terminal_view.set_active(second));
    insert(&workbench, None, "\u{AE00}", cx);
    let shows = workbench.read_with(cx, |workbench, _| [first, second].map(|id| workbench.terminal_composition_view(id).is_some()));
    assert_eq!(shows, [false, true]);
    cx.simulate_keystrokes("enter");
    assert_eq!(typed(&workbench, cx), ["\u{AE00}", "\r"]);
    workbench.update(cx, |workbench, _| workbench.terminal_view.set_active(first));
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
}

/// A click in the terminal ends the composition, as a press on xterm's element ends its textarea's: the syllable
/// the input method inserted is typed.
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_click_ends_the_composition_of_inserted_text(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    insert(&workbench, None, "\u{D55C}", cx);
    let pane = workbench.read_with(cx, |workbench, _| {
        let view = &workbench.terminal_view;
        *view.pane_bounds.get(&view.active_instance_id().unwrap()).expect("the pane was painted")
    });
    cx.simulate_mouse_down(pane.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(pane.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
    assert!(cx.debug_bounds("terminal-composition-view").is_none());
}

/// A click during a marked composition: GPUI has the input method drop the text, then unmarks it (gpui-fast's
/// `gpui_platform_macos`, `handle_view_event`). Unmarked text stays where it was inserted, so it is typed.
#[gpui::test]
fn unmarked_text_is_typed(cx: &mut TestAppContext) {
    let (workbench, cx) = focused_terminal(cx);
    compose(&workbench, "\u{D55C}", cx);
    workbench.update_in(cx, |workbench, window, cx| workbench.unmark_text(window, cx));
    cx.run_until_parked();
    assert_eq!(typed(&workbench, cx), ["\u{D55C}"]);
    assert!(!workbench.read_with(cx, |workbench, _| workbench.terminal_composing()));
    assert!(cx.debug_bounds("terminal-composition-view").is_none());
}

/// A marked composition is the focused terminal's: an empty one from the input method cancels it, and one left when
/// the focus goes elsewhere does not stay to keep the keys from the keybindings.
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
