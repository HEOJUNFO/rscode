//! xterm.js `CompositionHelper` (browser/input/CompositionHelper.ts): the text an input method composes shows in the
//! composition view over the cursor, and reaches the shell once the input method commits it. The composition events
//! of xterm's textarea are the platform's text input here, which `workbench/text_input.rs` hands to these.

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Subscription, Window, div, prelude::*, px};

use super::Workbench;
use super::terminal_view::grid;

/// `_isComposing` with the composition view's text.
pub(super) struct Composition {
    text: String,
    /// The composition is the focused textarea's: it ends when the terminal loses the focus.
    _blur: Subscription,
}

impl Workbench {
    /// `isComposing`: the input method owns the keys.
    pub(super) fn terminal_composing(&self) -> bool {
        self.terminal_view.composition.is_some()
    }

    /// The composed text as the platform's marked text, in UTF-16 units from 0: the terminal has no other text to edit.
    pub(super) fn terminal_marked_range(&self) -> Option<Range<usize>> {
        self.terminal_view.composition.as_ref().map(|composition| 0..composition.text.encode_utf16().count())
    }

    /// `compositionstart` and `compositionupdate`: the composition view shows `text`. An empty one hides it, with
    /// nothing sent.
    pub(super) fn terminal_composition_update(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_view.composition = match text.is_empty() {
            true => None,
            false => {
                let focus = self.terminal_view.focus.clone();
                let blur = cx.on_blur(&focus, window, |workbench, _, cx| {
                    workbench.terminal_view.composition = None;
                    cx.notify();
                });
                Some(Composition { text: text.to_owned(), _blur: blur })
            }
        };
        cx.notify();
    }

    /// `_finalizeComposition`: the composition view hides and what the input method commits is typed input. Text an
    /// input method inserts without composing (a digit while it is on) comes the same way.
    pub(super) fn terminal_composition_commit(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_view.composition = None;
        // The quick fix widget takes the keys while it shows (`terminal_key`).
        if !text.is_empty() && !self.action_widget_visible() {
            self.terminal_typed(text, window, cx);
            self.sync_terminals_to_host();
        }
        cx.notify();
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
        let composition = view.composition.as_ref().filter(|_| view.active_instance_id() == Some(id))?;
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
                .child(composition.text.clone())
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;
