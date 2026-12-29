//! What the way to a server asks and tells the user, such as the questions of `ssh`.

use tokio::sync::oneshot;

use crate::hello::Secret;
use crate::rex::Rex;
use crate::shared::{Shared, lock};

/// While the client is not connected yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WayState {
    /// What the program that leads to the server printed, such as a link to open. From another
    /// computer: only text to show.
    pub said: String,
    pub question: Option<Question>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// For [`Rex::answer_way`].
    pub id: u64,
    pub text: String,
    pub kind: QuestionKind,
    /// The last answer to the same question was refused.
    pub again: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionKind {
    /// A password, a passphrase or a code: hide what is typed.
    Secret,
    /// Whether the key of a computer that `ssh` does not know is the right one.
    HostKey,
    /// Yes or no.
    Confirm,
}

/// Who waits for the answer. `None` is no.
pub(crate) type Waiting = Option<(u64, oneshot::Sender<Option<Secret>>)>;

impl Rex {
    /// Answers the question of [`WayState`]. `None` declines: the client then stops and waits for
    /// [`Rex::retry_now`]. An answer to an older question changes nothing.
    pub fn answer_way(&self, id: u64, answer: Option<Secret>) {
        let asked = lock(&self.shared.waiting).take_if(|(asked, _)| *asked == id);
        if let Some((_, sender)) = asked {
            // Hidden at once: the next one can come before `ssh` has read this answer.
            self.shared.edit_way(|way| way.question = None);
            let _ = sender.send(answer);
        }
    }
}

impl Shared {
    pub fn edit_way(&self, edit: impl FnOnce(&mut WayState)) {
        self.model().edit_way(edit);
        self.changed();
    }

    /// Shows a question. The answer is an error when nobody can answer any more.
    pub fn ask(
        &self,
        text: String,
        kind: QuestionKind,
        again: bool,
    ) -> oneshot::Receiver<Option<Secret>> {
        let id = self.next_op();
        let (sender, answer) = oneshot::channel();
        *lock(&self.waiting) = Some((id, sender));
        self.edit_way(|way| {
            way.question = Some(Question {
                id,
                text,
                kind,
                again,
            });
        });
        answer
    }

    /// Nobody waits for the answer any more.
    pub fn forget_question(&self) {
        *lock(&self.waiting) = None;
        self.edit_way(|way| way.question = None);
    }
}
