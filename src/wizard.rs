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
    shortcut: bool,
    startup: bool,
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
pub(crate) struct Installation {
    pub(crate) timer: usize,
    pub(crate) percent: u8,
    pub(crate) cancelling: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Welcome,
    Options,
    Installing(Installation),
    Result(Outcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    None,
    ShowPage,
    StartInstallation(usize),
    StopTimer(usize),
    RepaintProgress,
    Finish(CompletionOptions),
    Close,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Wizard {
    pub(crate) page: Page,
    pub(crate) completion: CompletionOptions,
    last_timer: usize,
}

impl Wizard {
    pub(crate) fn primary(&mut self) -> Action {
        match self.page {
            Page::Welcome | Page::Result(Outcome::Failure | Outcome::Cancelled) => {
                self.page = Page::Options;
                Action::ShowPage
            }
            Page::Options => {
                self.last_timer = self.last_timer.wrapping_add(1).max(1);
                self.page = Page::Installing(Installation {
                    timer: self.last_timer,
                    percent: 0,
                    cancelling: false,
                });
                Action::StartInstallation(self.last_timer)
            }
            Page::Installing(_) => Action::None,
            Page::Result(Outcome::Success) => Action::Finish(self.completion),
        }
    }

    pub(crate) fn secondary(&mut self) -> Action {
        match self.page {
            Page::Options => {
                self.page = Page::Welcome;
                Action::ShowPage
            }
            Page::Result(Outcome::Failure | Outcome::Cancelled) => Action::Close,
            _ => Action::None,
        }
    }

    pub(crate) fn toggle_completion(&mut self, option: CompletionOption) -> bool {
        if self.page != Page::Result(Outcome::Success) {
            return false;
        }
        let checked = match option {
            CompletionOption::Shortcut => &mut self.completion.shortcut,
            CompletionOption::Startup => &mut self.completion.startup,
        };
        *checked = !*checked;
        true
    }

    pub(crate) fn installation_finished(&mut self, timer: usize, outcome: Outcome) -> Action {
        self.end_installation(timer, Page::Result(outcome))
    }

    pub(crate) fn directory_failed(&mut self, timer: usize) -> Action {
        self.end_installation(timer, Page::Options)
    }

    fn end_installation(&mut self, timer: usize, page: Page) -> Action {
        if matches!(self.page, Page::Installing(installation) if installation.timer == timer) {
            self.page = page;
            Action::StopTimer(timer)
        } else {
            Action::None
        }
    }

    pub(crate) fn cancelling(&mut self) -> Action {
        let Page::Installing(mut installation) = self.page else {
            return Action::None;
        };
        installation.cancelling = true;
        self.page = Page::Installing(installation);
        Action::ShowPage
    }

    pub(crate) fn update_progress(&mut self, timer: usize, percent: u8) -> Action {
        let Page::Installing(mut installation) = self.page else {
            return Action::None;
        };
        // KillTimer can leave messages from an earlier attempt in the queue.
        if installation.timer != timer || installation.cancelling || percent <= installation.percent
        {
            return Action::None;
        }
        installation.percent = percent;
        self.page = Page::Installing(installation);
        Action::RepaintProgress
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_can_return_to_welcome() {
        let mut wizard = Wizard::default();
        assert_eq!(wizard.primary(), Action::ShowPage);
        assert_eq!(wizard.secondary(), Action::ShowPage);
        assert_eq!(wizard.page, Page::Welcome);
    }

    #[test]
    fn successful_installation_reports_progress_and_finishes() {
        let mut wizard = Wizard::default();
        wizard.primary();
        assert_eq!(wizard.primary(), Action::StartInstallation(1));

        assert_eq!(wizard.update_progress(1, 50), Action::RepaintProgress);
        assert!(matches!(
            wizard.page,
            Page::Installing(Installation { percent: 50, .. })
        ));

        assert_eq!(
            wizard.installation_finished(1, Outcome::Success),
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
        let _ = wizard.primary();
        assert!(!wizard.toggle_completion(CompletionOption::Startup));
        let _ = wizard.installation_finished(1, Outcome::Success);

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
    fn failed_installation_returns_to_options_for_another_attempt() {
        let mut wizard = Wizard::default();
        wizard.primary();
        assert_eq!(wizard.primary(), Action::StartInstallation(1));

        assert_eq!(
            wizard.installation_finished(1, Outcome::Failure),
            Action::StopTimer(1)
        );
        assert_eq!(wizard.page, Page::Result(Outcome::Failure));
        assert_eq!(wizard.primary(), Action::ShowPage);
        assert_eq!(wizard.primary(), Action::StartInstallation(2));
    }

    #[test]
    fn directory_failure_returns_directly_to_options_for_retry() {
        let mut wizard = Wizard::default();
        wizard.primary();
        assert_eq!(wizard.primary(), Action::StartInstallation(1));
        assert_eq!(wizard.directory_failed(1), Action::StopTimer(1));
        assert_eq!(wizard.page, Page::Options);
        assert_eq!(wizard.primary(), Action::StartInstallation(2));
        assert_eq!(wizard.directory_failed(1), Action::None);
    }

    #[test]
    fn messages_from_cancelled_installation_cannot_advance_a_retry() {
        let mut wizard = Wizard::default();
        wizard.primary();
        assert_eq!(wizard.primary(), Action::StartInstallation(1));
        assert_eq!(wizard.primary(), Action::None);
        assert_eq!(wizard.cancelling(), Action::ShowPage);
        assert_eq!(wizard.update_progress(1, 99), Action::None);
        assert!(matches!(
            wizard.page,
            Page::Installing(Installation {
                cancelling: true,
                ..
            })
        ));
        assert_eq!(
            wizard.installation_finished(1, Outcome::Cancelled),
            Action::StopTimer(1)
        );
        assert_eq!(wizard.page, Page::Result(Outcome::Cancelled));

        wizard.primary();
        assert_eq!(wizard.primary(), Action::StartInstallation(2));
        assert_eq!(wizard.update_progress(1, 99), Action::None);
        assert_eq!(
            wizard.installation_finished(1, Outcome::Success),
            Action::None
        );
        assert!(matches!(
            wizard.page,
            Page::Installing(Installation {
                timer: 2,
                percent: 0,
                ..
            })
        ));
    }
}
