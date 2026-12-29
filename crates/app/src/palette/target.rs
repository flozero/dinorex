//! What the commands of the palette are about: what was current when it opened. Another app or a
//! script can show another tab meanwhile, or close the pane.

use crate::actions::{self, Call, NotDone};
use crate::workspace::{Named, Workspace};
use gpui::{Context, Window};

const GONE: &str = "What this was about has just closed.";

impl Workspace {
    /// `None` while it is still current: the actions find it by themselves.
    fn palette_target(&self, cx: &Context<Self>) -> Option<Named> {
        let about = self.palette.as_ref()?.about.clone()?;
        let about = about.known(self.core().read(cx).rex());
        (self.here(cx).as_ref() != Some(&about)).then_some(about)
    }

    /// Lets a page say what can run on it.
    pub(super) fn on_palette_target<R>(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
    ) -> R {
        let target = self.palette_target(cx);
        match target.filter(|target| self.missing(target, cx).is_none()) {
            Some(target) => self.with_target(target, |this| run(this, cx)),
            None => run(self, cx),
        }
    }

    pub(super) fn run_from_palette(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.palette_target(cx);
        let is_gone = |target: &Named| self.missing(target, cx).is_some();
        let target = match target.filter(is_gone) {
            Some(_) if actions::needs_place(&call.name) => return self.refuse(GONE.into(), cx),
            Some(_) => None,
            None => self.palette_target(cx),
        };
        if !actions::opens_page(&call.name) {
            self.answered(window, cx);
            // What acts on the panes must show them.
            if !crate::settings::lets(&call.name) {
                self.close_settings(window, cx);
            }
        } else if let Some(palette) = &mut self.palette {
            palette.answers = true;
        }
        let done = match target {
            Some(target) => {
                self.with_target(target, |this| actions::perform(this, call, window, cx))
            }
            None => actions::perform(self, call, window, cx),
        };
        if let Some(palette) = &mut self.palette {
            palette.answers = false;
        }
        // It could act when it was chosen, or a moment before.
        if let Err(NotDone::Unavailable(why)) = done {
            crate::failure::say(why, cx);
        }
    }
}
