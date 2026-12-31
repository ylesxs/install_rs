#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Flow {
    #[default]
    Install,
    Uninstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Success,
    Failure,
    Cancelled,
}

#[derive(Clone, Copy)]
pub(crate) enum CompletionOption {
    Shortcut,
    Startup,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CompletionOptions {
    pub(crate) shortcut: bool,
    pub(crate) startup: bool,
}

impl CompletionOptions {
    pub(crate) fn selected(self, option: CompletionOption) -> bool {
        match option {
            CompletionOption::Shortcut => self.shortcut,
            CompletionOption::Startup => self.startup,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub(crate) timer: usize,
    pub(crate) percent: u8,
    pub(crate) cancelling: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    Loading,
    #[default]
    Ready,
    Progress(Progress),
    Result(Outcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    None,
    ShowPage,
    Start(usize),
    StopTimer(usize),
    RepaintProgress,
    Finish(CompletionOptions),
    Close,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Wizard {
    pub(crate) upgrading: bool,
    pub(crate) flow: Flow,
    pub(crate) page: Page,
    pub(crate) completion: CompletionOptions,
    last_timer: usize,
}

impl Wizard {
    pub(crate) fn new(flow: Flow) -> Self {
        Self {
            flow,
            ..Self::default()
        }
    }

    pub(crate) fn shows_directory(self) -> bool {
        self.flow == Flow::Install && self.page == Page::Ready
    }

    pub(crate) fn loaded(&mut self) -> Action {
        if self.page != Page::Loading {
            return Action::None;
        }
        self.page = Page::Ready;
        Action::ShowPage
    }

    pub(crate) fn primary(&mut self) -> Action {
        match self.page {
            Page::Result(Outcome::Failure | Outcome::Cancelled) if !self.upgrading => {
                self.page = Page::Ready;
                Action::ShowPage
            }
            Page::Ready | Page::Result(Outcome::Failure | Outcome::Cancelled) => {
                self.last_timer = self.last_timer.wrapping_add(1).max(1);
                self.page = Page::Progress(Progress {
                    timer: self.last_timer,
                    percent: 0,
                    cancelling: false,
                });
                Action::Start(self.last_timer)
            }
            Page::Loading | Page::Progress(_) => Action::None,
            Page::Result(Outcome::Success) if self.flow == Flow::Install => {
                Action::Finish(self.completion)
            }
            Page::Result(Outcome::Success) => Action::Close,
        }
    }

    pub(crate) fn secondary(self) -> Action {
        match self.page {
            Page::Ready if self.flow == Flow::Uninstall => Action::Close,
            Page::Result(Outcome::Failure | Outcome::Cancelled) => Action::Close,
            _ => Action::None,
        }
    }

    pub(crate) fn toggle_completion(&mut self, option: CompletionOption) -> bool {
        if self.flow != Flow::Install || self.page != Page::Result(Outcome::Success) {
            return false;
        }
        let checked = match option {
            CompletionOption::Shortcut => &mut self.completion.shortcut,
            CompletionOption::Startup => &mut self.completion.startup,
        };
        *checked = !*checked;
        true
    }

    pub(crate) fn operation_finished(&mut self, timer: usize, outcome: Outcome) -> Action {
        self.end_operation(timer, Page::Result(outcome))
    }

    pub(crate) fn directory_failed(&mut self, timer: usize) -> Action {
        self.end_operation(timer, Page::Ready)
    }

    fn end_operation(&mut self, timer: usize, page: Page) -> Action {
        if matches!(self.page, Page::Progress(progress) if progress.timer == timer) {
            self.page = page;
            Action::StopTimer(timer)
        } else {
            Action::None
        }
    }

    pub(crate) fn cancelling(&mut self) -> Action {
        let Page::Progress(mut progress) = self.page else {
            return Action::None;
        };
        progress.cancelling = true;
        self.page = Page::Progress(progress);
        Action::ShowPage
    }

    pub(crate) fn update_progress(&mut self, timer: usize, percent: u8) -> Action {
        let Page::Progress(mut progress) = self.page else {
            return Action::None;
        };
        // KillTimer can leave messages from an earlier attempt in the queue.
        if progress.timer != timer || progress.cancelling || percent <= progress.percent {
            return Action::None;
        }
        progress.percent = percent;
        self.page = Page::Progress(progress);
        Action::RepaintProgress
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_wait_for_confirmation_before_starting_and_retry_the_chosen_directory() {
        let mut wizard = Wizard {
            page: Page::Loading,
            ..Wizard::default()
        };
        assert_eq!(wizard.loaded(), Action::ShowPage);
        assert!(wizard.shows_directory());

        wizard.upgrading = true;
        wizard.page = Page::Loading;
        assert_eq!(wizard.loaded(), Action::ShowPage);
        assert!(wizard.shows_directory());
        assert_eq!(wizard.loaded(), Action::None);
        assert_eq!(wizard.primary(), Action::Start(1));
        assert!(!wizard.shows_directory());
        assert_eq!(
            wizard.operation_finished(1, Outcome::Failure),
            Action::StopTimer(1)
        );
        assert_eq!(wizard.primary(), Action::Start(2));
        assert_eq!(
            wizard.operation_finished(2, Outcome::Cancelled),
            Action::StopTimer(2)
        );
        assert_eq!(wizard.primary(), Action::Start(3));
        assert_eq!(
            wizard.operation_finished(3, Outcome::Success),
            Action::StopTimer(3)
        );
        assert_eq!(
            wizard.primary(),
            Action::Finish(CompletionOptions::default())
        );
    }

    #[test]
    fn uninstall_can_be_declined_and_finishes_without_installation_choices() {
        let mut wizard = Wizard::new(Flow::Uninstall);
        assert!(!wizard.shows_directory());
        assert_eq!(wizard.secondary(), Action::Close);
        assert_eq!(wizard.page, Page::Ready);
        assert_eq!(wizard.primary(), Action::Start(1));
        assert_eq!(
            wizard.operation_finished(1, Outcome::Success),
            Action::StopTimer(1)
        );
        assert!(!wizard.toggle_completion(CompletionOption::Shortcut));
        assert_eq!(wizard.primary(), Action::Close);
    }

    #[test]
    fn successful_installation_reports_progress_and_finishes() {
        let mut wizard = Wizard::default();
        assert_eq!(wizard.primary(), Action::Start(1));

        assert_eq!(wizard.update_progress(1, 50), Action::RepaintProgress);
        assert!(matches!(
            wizard.page,
            Page::Progress(Progress { percent: 50, .. })
        ));

        assert_eq!(
            wizard.operation_finished(1, Outcome::Success),
            Action::StopTimer(1)
        );
        assert_eq!(wizard.page, Page::Result(Outcome::Success));
        assert_eq!(
            wizard.primary(),
            Action::Finish(CompletionOptions::default())
        );
    }

    #[test]
    fn finish_returns_the_independent_choices_from_the_success_page() {
        let mut wizard = Wizard::default();
        assert!(!wizard.toggle_completion(CompletionOption::Shortcut));
        let _ = wizard.primary();
        assert!(!wizard.toggle_completion(CompletionOption::Startup));
        let _ = wizard.operation_finished(1, Outcome::Success);

        assert_eq!(wizard.completion, CompletionOptions::default());
        assert!(wizard.toggle_completion(CompletionOption::Shortcut));
        assert!(!wizard.completion.selected(CompletionOption::Startup));
        assert!(wizard.toggle_completion(CompletionOption::Startup));
        assert!(wizard.toggle_completion(CompletionOption::Shortcut));
        assert_eq!(
            wizard.primary(),
            Action::Finish(CompletionOptions {
                shortcut: false,
                startup: true
            })
        );
    }

    #[test]
    fn failed_installation_returns_to_the_install_screen_for_another_attempt() {
        let mut wizard = Wizard::default();
        assert_eq!(wizard.primary(), Action::Start(1));

        assert_eq!(
            wizard.operation_finished(1, Outcome::Failure),
            Action::StopTimer(1)
        );
        assert_eq!(wizard.page, Page::Result(Outcome::Failure));
        assert_eq!(wizard.primary(), Action::ShowPage);
        assert_eq!(wizard.primary(), Action::Start(2));
    }

    #[test]
    fn directory_failure_returns_directly_to_the_install_screen_for_retry() {
        let mut wizard = Wizard::default();
        assert_eq!(wizard.primary(), Action::Start(1));
        assert_eq!(wizard.directory_failed(1), Action::StopTimer(1));
        assert_eq!(wizard.page, Page::Ready);
        assert_eq!(wizard.primary(), Action::Start(2));
        assert_eq!(wizard.directory_failed(1), Action::None);
    }

    #[test]
    fn messages_from_cancelled_installation_cannot_advance_a_retry() {
        let mut wizard = Wizard::default();
        assert_eq!(wizard.primary(), Action::Start(1));
        assert_eq!(wizard.primary(), Action::None);
        assert_eq!(wizard.cancelling(), Action::ShowPage);
        assert_eq!(wizard.update_progress(1, 99), Action::None);
        assert!(matches!(
            wizard.page,
            Page::Progress(Progress {
                cancelling: true,
                ..
            })
        ));
        assert_eq!(
            wizard.operation_finished(1, Outcome::Cancelled),
            Action::StopTimer(1)
        );
        assert_eq!(wizard.page, Page::Result(Outcome::Cancelled));

        wizard.primary();
        assert_eq!(wizard.primary(), Action::Start(2));
        assert_eq!(wizard.update_progress(1, 99), Action::None);
        assert_eq!(wizard.operation_finished(1, Outcome::Success), Action::None);
        assert!(matches!(
            wizard.page,
            Page::Progress(Progress {
                timer: 2,
                percent: 0,
                ..
            })
        ));
    }
}
