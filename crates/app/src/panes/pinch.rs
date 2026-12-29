//! Two fingers on the touchpad: spread, the pane fills its tab; together, it goes back.

use super::PaneArea;
use dinorex_ui::Settings;
use gpui::{Context, PinchEvent, TouchPhase, Window};
use rex_client::{BlockId, SessionId};

/// How much of a change counts, from 1 for the first distance of the fingers.
const ENOUGH: f32 = 0.2;

impl PaneArea {
    pub(super) fn pinch(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        event: &PinchEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.phase {
            TouchPhase::Started => self.pinched = Some(0.),
            TouchPhase::Ended => self.pinched = None,
            _ => {}
        }
        let Some(pinched) = &mut self.pinched else {
            return;
        };
        *pinched += event.delta;
        let pinched = *pinched;
        if pinched.abs() < ENOUGH || !Settings::get(cx).touchpad_gestures {
            return;
        }
        // Once for each gesture.
        self.pinched = None;
        self.workspace.update(cx, |workspace, cx| {
            workspace.set_zoomed(session, block, pinched > 0., cx)
        });
    }
}
