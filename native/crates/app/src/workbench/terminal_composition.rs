//! xterm.js `CompositionHelper` (browser/input/CompositionHelper.ts): the text an input method composes shows in the
//! composition view over the cursor, and reaches the shell once the composition ends. The composition events of
//! xterm's textarea are the platform's text input here, which `workbench/text_input.rs` hands to these. On Linux the
//! terminal takes only what the input method commits (`terminal_view/ime.rs`).

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Subscription, Window, div, prelude::*, px};

use super::Workbench;
use super::terminal_view::grid;

/// `_isComposing` with the text of the textarea.
pub(super) struct Composition {
    /// What the input method sees: the text it marked, or the text it inserted since the composition began.
    text: String,
    /// How much of `text` is typed already. The rest shows in the composition view.
    typed: usize,
    /// The terminal the text is for.
    instance: u32,
    /// Whether the input method marked the text, which it then commits itself.
    marked: bool,
    /// The composition is the focused textarea's: it ends when the terminal loses the focus.
    _blur: Subscription,
}

/// Whether the macOS Korean input method may still be composing `text`. In a GPUI window it does not mark the
/// syllable it composes: it inserts it, reads it back and replaces it by range with each key, as the code editor
/// takes it (`replace_text_in_range`). Reading back something else, it marks from then on in every view of the
/// application, with the first jamo already typed.
fn composes(text: &str) -> bool {
    let hangul = |c| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{A960}'..='\u{A97F}' | '\u{AC00}'..='\u{D7FF}');
    cfg!(target_os = "macos") && !text.is_empty() && text.chars().all(hangul)
}

/// Whether `text` in place of `range` of `ended` is the text that is there: the input method inserting once more a
/// syllable it still holds. It was not given the key that ended the composition (the key was the terminal's), and
/// does this when its input source is left and selected again.
fn inserts_again(ended: &str, range: &Range<usize>, text: &str) -> bool {
    let units: Vec<u16> = ended.encode_utf16().collect();
    !range.is_empty() && units.get(range.clone()).is_some_and(|there| there.iter().copied().eq(text.encode_utf16()))
}

impl Workbench {
    /// `isComposing` with marked text: the input method owns the keys.
    pub(super) fn terminal_composing(&self) -> bool {
        self.terminal_view.composition.as_ref().is_some_and(|composition| composition.marked)
    }

    /// The composed text as the platform's marked text.
    pub(super) fn terminal_marked_range(&self) -> Option<Range<usize>> {
        self.terminal_composing().then(|| 0..self.terminal_composition_selection().end)
    }

    /// The text the platform's text input sees, in UTF-16 units from 0: the terminal has no other text to edit.
    pub(super) fn terminal_composition_text(&self, range: Range<usize>, adjusted_range: &mut Option<Range<usize>>) -> Option<String> {
        let units: Vec<u16> = self.terminal_view.composition.as_ref()?.text.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted_range = Some(range.clone());
        Some(String::from_utf16_lossy(&units[range]))
    }

    /// The cursor, after that text.
    pub(super) fn terminal_composition_selection(&self) -> Range<usize> {
        let end = self.terminal_view.composition.as_ref().map_or(0, |composition| composition.text.encode_utf16().count());
        end..end
    }

    /// `compositionstart` and `compositionupdate`: the composition goes on with `text`, for the terminal it began in
    /// or the active one.
    fn terminal_composition_set(&mut self, text: String, typed: usize, marked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.terminal_view.composition.take();
        let Some(instance) = previous.as_ref().map(|composition| composition.instance).or(self.terminal_view.active_instance_id()) else { return };
        let blur = previous.map(|composition| composition._blur).unwrap_or_else(|| {
            let focus = self.terminal_view.focus.clone();
            cx.on_blur(&focus, window, |workbench, window, cx| {
                // The input method still holds the text it marked and commits it itself.
                workbench.terminal_view.composition.take_if(|composition| composition.marked);
                workbench.terminal_composition_finalize(window, cx);
                cx.notify();
            })
        });
        self.terminal_view.composition = Some(Composition { text, typed, instance, marked, _blur: blur });
    }

    /// The input method marks `text` as the one it composes. An empty one hides the composition view, with nothing
    /// sent.
    pub(super) fn terminal_composition_update(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_composition_finalize(window, cx);
        if text.is_empty() {
            self.terminal_view.composition = None;
        } else {
            self.terminal_composition_set(text.to_owned(), 0, true, window, cx);
        }
        cx.notify();
    }

    /// The marked text stays without its mark, as inserted text does: it is typed input. GPUI unmarks it when a click
    /// ends the composition, once the input method dropped it.
    pub(super) fn terminal_composition_unmark(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(composition) = self.terminal_view.composition.take_if(|composition| composition.marked) {
            self.terminal_composition_typed(Some(composition.instance), &composition.text, window, cx);
            cx.notify();
        }
    }

    /// The input method inserts `text`: what it commits of the text it marked, or text at the cursor or in place of
    /// `range` of the text it inserted before. The end it may still compose shows in the composition view; the rest
    /// is typed input, as is text inserted without composing (a digit while the input method is on). A syllable a
    /// key ended and the input method inserts once more is typed already.
    pub(super) fn terminal_composition_insert(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ended = self.terminal_view.composition_ended.take();
        if self.terminal_view.composition.is_none() && ended.zip(range.as_ref()).is_some_and(|(ended, range)| inserts_again(&ended, range, text)) {
            return;
        }
        // The quick fix widget takes the keys while it shows (`terminal_key`).
        let text = if self.action_widget_visible() { "" } else { text };
        if self.terminal_composing() {
            let instance = self.terminal_view.composition.take().map(|composition| composition.instance);
            self.terminal_composition_typed(instance, text, window, cx);
            return cx.notify();
        }
        // The text is the pane's it began in: with another pane the active one since, it ends there.
        if self.terminal_view.composition.as_ref().is_some_and(|composition| Some(composition.instance) != self.terminal_view.active_instance_id()) {
            self.terminal_composition_finalize(window, cx);
        }
        let (mut inserted, mut typed) = self.terminal_view.composition.as_ref().map_or((String::new(), 0), |composition| (composition.text.clone(), composition.typed));
        let units: Vec<u16> = inserted.encode_utf16().collect();
        let typed_units = inserted[..typed].encode_utf16().count();
        match range.filter(|range| !range.is_empty() && range.start >= typed_units && range.end <= units.len()) {
            Some(range) => inserted = format!("{}{text}{}", String::from_utf16_lossy(&units[..range.start]), String::from_utf16_lossy(&units[range.end..])),
            None => {
                typed = inserted.len();
                inserted.push_str(text);
            }
        }
        if !composes(&inserted[typed..]) {
            typed = inserted.len();
        }
        let instance = self.terminal_view.composition.as_ref().map(|composition| composition.instance);
        let was_typed = self.terminal_view.composition.as_ref().map_or(0, |composition| composition.typed);
        let now_typed = inserted[was_typed.min(typed)..typed].to_owned();
        self.terminal_composition_set(inserted, typed, false, window, cx);
        self.terminal_composition_typed(instance, &now_typed, window, cx);
        cx.notify();
    }

    /// `_finalizeComposition`: the composition view hides and what is left of the text the input method inserted is
    /// typed input. A key does this before it is handled (`keydown`), as does a click and the terminal losing the
    /// focus. Marked text stays the input method's.
    pub(super) fn terminal_composition_finalize(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(composition) = self.terminal_view.composition.take_if(|composition| !composition.marked) {
            self.terminal_composition_typed(Some(composition.instance), &composition.text[composition.typed..], window, cx);
            self.terminal_view.composition_ended = Some(composition.text);
            cx.notify();
        }
    }

    /// Typed input for `instance`, or for the active terminal.
    fn terminal_composition_typed(&mut self, instance: Option<u32>, text: &str, window: &Window, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        match instance.filter(|instance| self.terminal_view.active_instance_id() != Some(*instance)) {
            // Another terminal became the active one since.
            Some(instance) => {
                if let Some(instance) = self.terminal_view.instance_mut(instance) {
                    instance.input(text);
                }
            }
            None => self.terminal_typed(text, window, cx),
        }
        self.sync_terminals_to_host();
    }

    /// The cursor's cell, where the composition view starts: the candidate window opens below it, as below the
    /// textarea `updateCompositionElements` moves there.
    pub(super) fn terminal_composition_bounds(&self) -> Option<Bounds<Pixels>> {
        let view = &self.terminal_view;
        let id = view.active_instance_id()?;
        grid::cursor_cell(*view.pane_bounds.get(&id)?, view.instance(id)?, &view.pane_metrics(id)?)
    }

    /// xterm.css `.composition-view` where `updateCompositionElements` puts it: the composed text in white on black
    /// from the cursor's cell, one cell high, no wider than the columns right of the cursor and showing its end
    /// when it is (`direction: rtl`).
    pub(super) fn terminal_composition_view(&self, id: u32) -> Option<AnyElement> {
        let view = &self.terminal_view;
        let composition = view.composition.as_ref().filter(|composition| composition.instance == id && composition.typed < composition.text.len())?;
        let (instance, pane, metrics) = (view.instance(id)?, view.pane_bounds.get(&id)?, view.pane_metrics(id)?);
        let cell = grid::cursor_cell(*pane, instance, &metrics)?;
        let grid_left = grid::grid_origin(*pane, instance).x;
        let max_width = grid_left + px(instance.term.columns() as f32 * metrics.cell_width) - cell.origin.x;
        Some(
            div()
                .debug_selector(|| "terminal-composition-view".into())
                .absolute()
                // The pane's bounds are the xterm element's, which a fixed width scrolls inside the pane.
                .left(cell.origin.x - pane.origin.x - px(instance.scroll_x))
                .top(cell.origin.y - pane.origin.y)
                .h(cell.size.height)
                .max_w(max_width)
                .overflow_hidden()
                .flex()
                .justify_end()
                .whitespace_nowrap()
                .bg(gpui::black())
                .text_color(gpui::white())
                .font_family(metrics.family.clone())
                .text_size(px(metrics.font_size))
                .line_height(cell.size.height)
                .child(composition.text[composition.typed..].to_owned())
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;
