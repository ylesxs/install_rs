use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::{from_mut, from_ref};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use install_rs_bundle::Bundle;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DC_BRUSH, EndPaint, GetStockObject, HDC, InvalidateRect, PAINTSTRUCT,
    RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow, ScreenToClient,
    SetBkColor, SetDCBrushColor, SetTextColor,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODT_BUTTON, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_RETURN,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging as win;
use windows::core::{Error, HSTRING, Result, w};

use crate::config::SetupConfig;
use crate::i18n::{self, DialogKind, show_dialog, tr};
use crate::installation::directory::{self, DirectoryEdit, DirectoryError, EDIT_ID};
use crate::installation::install::{InstallError, InstallTask};
use crate::installation::integration::{IntegrationResult, Package};
use crate::installation::maintenance::{Removal, RemovalTask, uninstall_title};
use crate::ui::layout::{Button, Layout, TITLE_BAR_HEIGHT, WIDTH, scale, window_height};
use crate::ui::paint::{ArtworkBytes, Painter};
use crate::ui::slideshow::SlideFrame;
use crate::ui::theme::{Palette, Theme, ThemeColors, ThemeWatch, WM_APP_THEME_CHANGED, color_ref};
use crate::ui::wizard::{Action, CompletionOptions, Flow, Outcome, Page, Wizard};

const LOADING_TIMER: usize = usize::MAX;
const TIMER_INTERVAL_MS: u32 = 80;
const SLIDESHOW_FRAME_INTERVAL_MS: u32 = 16;

pub(crate) fn run(
    removal: Option<Removal>,
    config: &SetupConfig,
    bundle: Option<Arc<Bundle>>,
) -> Result<()> {
    let (flow, title) = if removal.is_some() {
        (Flow::Uninstall, HSTRING::from(uninstall_title()))
    } else {
        (Flow::Install, HSTRING::from(tr("app.title")))
    };
    // SAFETY: Window registration, creation, and message dispatch occur on this UI thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem();
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = win::WNDCLASSW {
            hInstance: instance,
            hCursor: win::LoadCursorW(None, win::IDC_ARROW)?,
            lpszClassName: w!("InstallRsWizard"),
            lpfnWndProc: Some(window_proc),
            ..Default::default()
        };
        if win::RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }

        let mut wizard = Wizard::new(flow);
        if flow == Flow::Install {
            wizard.page = Page::Loading;
        }
        let state = WizardWindow {
            painter: Painter::new(config, bundle.as_deref(), wizard.page)?,
            bundle,
            artwork_worker: RefCell::new(None),
            slideshow_start: Cell::new(None),
            slide_frame: Cell::new(None),
            colors: config.colors,
            theme: Cell::new(Theme::system()),
            theme_watch: RefCell::new(None),
            dpi: Cell::new(dpi),
            buttons: Cell::new(None),
            wizard: Cell::new(wizard),
            package: RefCell::new(None),
            removal,
            directory: OnceCell::new(),
            task: RefCell::new(None),
            detail: RefCell::new(None),
        };
        let mut work_area = RECT::default();
        win::SystemParametersInfoW(
            win::SPI_GETWORKAREA,
            0,
            Some(from_mut(&mut work_area).cast()),
            win::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )?;
        let width = scale(WIDTH, dpi);
        let height = scale(window_height(flow), dpi);
        // Declared after the state so window destruction always happens first.
        let window = NativeWindow(win::CreateWindowExW(
            win::WS_EX_APPWINDOW,
            class.lpszClassName,
            &title,
            win::WS_CAPTION | win::WS_SYSMENU | win::WS_MINIMIZEBOX | win::WS_CLIPCHILDREN,
            work_area.left + (work_area.right - work_area.left - width) / 2,
            work_area.top + (work_area.bottom - work_area.top - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            Some(from_ref(&state).cast()),
        )?);
        win::SetWindowPos(
            window.0,
            None,
            0,
            0,
            0,
            0,
            win::SWP_FRAMECHANGED
                | win::SWP_NOMOVE
                | win::SWP_NOSIZE
                | win::SWP_NOZORDER
                | win::SWP_NOACTIVATE,
        )?;
        let corners = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            window.0,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            from_ref(&corners).cast(),
            size_of_val(&corners) as u32,
        );

        let buttons = Buttons::new(window.0, instance)?;
        if let Some(bundle) = &state.bundle {
            let directory = DirectoryEdit::new(window.0, instance, dpi, &bundle.settings)?;
            win::SetWindowPos(
                directory.hwnd,
                Some(buttons.get(Button::CaptionClose)),
                0,
                0,
                0,
                0,
                win::SWP_NOMOVE | win::SWP_NOSIZE | win::SWP_NOACTIVATE,
            )?;
            let _ = state.directory.set(directory);
        }
        state.buttons.set(Some(buttons));
        state.theme_watch.replace(ThemeWatch::start(window.0).ok());
        state.refresh_theme(window.0);
        state.show_page(window.0);
        let _ = win::ShowWindow(window.0, win::SW_SHOWNORMAL);
        win::SendMessageW(
            window.0,
            win::WM_CHANGEUISTATE,
            Some(WPARAM(win::UIS_INITIALIZE as usize)),
            None,
        );
        if flow == Flow::Install {
            // Paint the placeholder before scheduling the remaining artwork.
            let _ = RedrawWindow(
                Some(window.0),
                None,
                None,
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
            state.begin_loading(window.0, config);
        }
        let mut message = win::MSG::default();
        loop {
            match win::GetMessageW(&mut message, None, 0, 0).0 {
                -1 => return Err(Error::from_thread()),
                0 => return Ok(()),
                _ => {}
            }
            // Owner-drawn push buttons handle Space themselves. Enter activates the focused one.
            if message.message == win::WM_KEYDOWN
                && message.wParam.0 == usize::from(VK_RETURN.0)
                && buttons.contains(message.hwnd)
            {
                // Key repeat must not continue through a newly displayed page.
                if message.lParam.0 & (1 << 30) == 0 && win::IsWindowVisible(message.hwnd).as_bool()
                {
                    win::SendMessageW(message.hwnd, win::BM_CLICK, None, None);
                }
            } else if !win::IsDialogMessageW(window.0, &message).as_bool() {
                let _ = win::TranslateMessage(&message);
                win::DispatchMessageW(&message);
            }
        }
    }
}

struct NativeWindow(HWND);

impl Drop for NativeWindow {
    fn drop(&mut self) {
        // SAFETY: This guard is dropped on the creating thread, before its window state.
        unsafe {
            if win::IsWindow(Some(self.0)).as_bool() {
                let _ = win::DestroyWindow(self.0);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Buttons {
    handles: [HWND; Button::SLOT_COUNT],
}

impl Buttons {
    fn new(parent: HWND, instance: HINSTANCE) -> Result<Self> {
        let mut handles = [HWND::default(); Button::SLOT_COUNT];
        for kind in Button::TAB_ORDER {
            handles[kind.index()] = create_button(parent, instance, kind)?;
        }
        Ok(Self { handles })
    }

    fn get(self, kind: Button) -> HWND {
        self.handles[kind.index()]
    }

    fn all(self) -> impl Iterator<Item = (Button, HWND)> {
        Button::TAB_ORDER
            .into_iter()
            .map(move |kind| (kind, self.get(kind)))
    }

    fn contains(self, hwnd: HWND) -> bool {
        self.all().any(|(_, button)| button == hwnd)
    }
}

enum Task {
    Install(InstallTask),
    Uninstall(RemovalTask),
}

enum WorkResult {
    Install(std::result::Result<Package, InstallError>),
    Uninstall(IntegrationResult),
}

impl Task {
    fn poll(&mut self) -> Option<(u8, Option<WorkResult>)> {
        match self {
            Self::Install(task) if task.is_paused() => None,
            Self::Install(task) => Some((task.progress(), task.result().map(WorkResult::Install))),
            Self::Uninstall(task) => {
                Some((task.progress(), task.result().map(WorkResult::Uninstall)))
            }
        }
    }
}

struct WizardWindow {
    painter: Painter,
    bundle: Option<Arc<Bundle>>,
    artwork_worker: RefCell<Option<JoinHandle<ArtworkBytes>>>,
    slideshow_start: Cell<Option<Instant>>,
    slide_frame: Cell<Option<SlideFrame>>,
    colors: ThemeColors,
    theme: Cell<Theme>,
    theme_watch: RefCell<Option<ThemeWatch>>,
    dpi: Cell<u32>,
    buttons: Cell<Option<Buttons>>,
    wizard: Cell<Wizard>,
    package: RefCell<Option<Package>>,
    removal: Option<Removal>,
    directory: OnceCell<DirectoryEdit>,
    task: RefCell<Option<Task>>,
    detail: RefCell<Option<HSTRING>>,
}

impl WizardWindow {
    fn begin_loading(&self, hwnd: HWND, config: &SetupConfig) {
        let bundle = self.bundle.clone();
        let welcome = config.welcome_image.clone();
        let slides = config.slideshow.images.clone();
        let worker = thread::Builder::new()
            .spawn(move || ArtworkBytes::read(bundle.as_deref(), welcome.as_deref(), &slides));

        if let Ok(worker) = worker {
            self.artwork_worker.replace(Some(worker));
            // SAFETY: The loading timer belongs to the live window on this thread.
            if unsafe {
                win::SetTimer(Some(hwnd), LOADING_TIMER, SLIDESHOW_FRAME_INTERVAL_MS, None)
            } != 0
            {
                return;
            }
            self.finish_loading(hwnd);
        } else {
            let images = ArtworkBytes::read(
                self.bundle.as_deref(),
                config.welcome_image.as_deref(),
                &config.slideshow.images,
            );
            self.show_ready(hwnd, images);
        }
    }

    fn finish_loading(&self, hwnd: HWND) {
        // SAFETY: The timer was created for this window on the owning thread.
        let _ = unsafe { win::KillTimer(Some(hwnd), LOADING_TIMER) };
        let images = self
            .artwork_worker
            .take()
            .and_then(|worker| worker.join().ok())
            .unwrap_or_default();
        self.show_ready(hwnd, images);
    }

    fn show_ready(&self, hwnd: HWND, images: ArtworkBytes) {
        self.painter.set_artwork(images);
        let mut wizard = self.wizard.get();
        wizard.page = Page::Ready;
        self.wizard.set(wizard);
        self.show_page(hwnd);
    }

    fn palette(&self) -> &Palette {
        self.colors.palette(self.theme.get())
    }

    fn refresh_theme(&self, hwnd: HWND) {
        let theme = Theme::system();
        if self.theme.replace(theme) != theme {
            // SAFETY: Invalidate the live controls on the owning UI thread, including the edit.
            unsafe {
                let _ = RedrawWindow(
                    Some(hwnd),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
        }
    }

    fn layout(&self, window: HWND) -> Option<Layout> {
        let mut client = RECT::default();
        // SAFETY: The installer and its focus both belong to this UI thread.
        let focus = unsafe {
            win::GetClientRect(window, &mut client).ok()?;
            GetFocus()
        };
        (client.right > 0 && client.bottom > 0).then_some(Layout {
            client,
            dpi: self.dpi.get(),
            wizard: self.wizard.get(),
            directory_focused: self.directory.get().is_some_and(|edit| focus == edit.hwnd),
        })
    }

    fn place_controls(&self, window: HWND) {
        let (Some(buttons), Some(layout)) = (self.buttons.get(), self.layout(window)) else {
            return;
        };
        // SAFETY: The controls are children of `window` on the current thread.
        unsafe {
            for (kind, button) in buttons.all() {
                let area = layout.button(kind);
                let _ = win::MoveWindow(
                    button,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    true,
                );
            }
            if let Some(edit) = self.directory.get() {
                let area = layout.directory_edit();
                let _ = win::MoveWindow(
                    edit.hwnd,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    true,
                );
            }
        }
    }

    fn sync_controls(&self) {
        let Some(buttons) = self.buttons.get() else {
            return;
        };
        let wizard = self.wizard.get();
        // SAFETY: These are the live child controls in this window's UI thread.
        unsafe {
            for (kind, control) in buttons.all() {
                if let Some(label) = kind.control_label(wizard) {
                    let _ = win::SetWindowTextW(control, &label);
                    let _ = win::ShowWindow(control, win::SW_SHOWNA);
                } else {
                    let _ = win::ShowWindow(control, win::SW_HIDE);
                }
            }
            if let Some(edit) = self.directory.get() {
                let command = if wizard.shows_directory() {
                    win::SW_SHOWNA
                } else {
                    win::SW_HIDE
                };
                let _ = win::ShowWindow(edit.hwnd, command);
            }
        }
    }

    fn show_page(&self, hwnd: HWND) {
        self.place_controls(hwnd);
        self.sync_controls();
        // SAFETY: The HWND and its children are created and updated on this thread.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
            if win::GetForegroundWindow() == hwnd {
                if matches!(self.wizard.get().page, Page::Progress(_)) {
                    let _ = SetFocus(Some(hwnd));
                } else {
                    self.focus_action();
                }
            }
        }
    }

    fn focus_action(&self) {
        if let Some(button) = Button::preferred(self.wizard.get())
            && let Some(buttons) = self.buttons.get()
        {
            // SAFETY: The preferred action is a visible child on this UI thread.
            let _ = unsafe { SetFocus(Some(buttons.get(button))) };
        }
    }

    fn click(&self, hwnd: HWND, button: Button) {
        let mut wizard = self.wizard.get();
        if button.label(wizard).is_none() {
            return;
        }
        let action = match button {
            Button::Minimize => {
                // SAFETY: The welcome window is owned by the current UI thread.
                let _ = unsafe { win::ShowWindow(hwnd, win::SW_MINIMIZE) };
                return;
            }
            Button::CaptionClose if matches!(wizard.page, Page::Progress(_)) => {
                self.confirm_cancel(hwnd);
                return;
            }
            Button::CaptionClose => Action::Close,
            Button::Primary if wizard.shows_directory() && !self.validate_directory(hwnd) => {
                return;
            }
            Button::Primary => wizard.primary(),
            Button::Secondary => wizard.secondary(),
            Button::Browse => {
                self.browse_directory(hwnd);
                return;
            }
            Button::CreateShortcut | Button::StartWithWindows => {
                if button
                    .completion_option()
                    .is_some_and(|option| wizard.toggle_completion(option))
                {
                    self.wizard.set(wizard);
                    self.sync_controls();
                }
                return;
            }
        };
        self.wizard.set(wizard);
        self.apply(hwnd, action);
    }

    fn validate_directory(&self, hwnd: HWND) -> bool {
        let Some(edit) = self.directory.get() else {
            return false;
        };
        let Err(error) = directory::validate(&edit.path()) else {
            return true;
        };
        self.show_directory_error(hwnd, error.message());
        false
    }

    fn browse_directory(&self, hwnd: HWND) {
        let Some(edit) = self.directory.get() else {
            return;
        };
        let result = directory::browse(hwnd, &edit.path());
        if !self.wizard.get().shows_directory() {
            return;
        }
        let error = match result {
            Ok(Some(path)) => edit
                .set_path(&path)
                .err()
                .map(|_| DirectoryError::PickerUnavailable),
            Ok(None) => return,
            Err(_) => Some(DirectoryError::PickerUnavailable),
        };
        if let Some(error) = error {
            self.show_directory_error(hwnd, error.message());
        }
    }

    fn show_directory_error(&self, hwnd: HWND, message: &str) {
        show_dialog(
            Some(hwnd),
            message,
            tr("directory.label"),
            DialogKind::Warning,
        );
        if let Some(edit) = self.directory.get() {
            // SAFETY: The owner and its edit belong to this thread.
            let _ = unsafe { SetFocus(Some(edit.hwnd)) };
        }
    }

    fn confirm_cancel(&self, hwnd: HWND) {
        let paused =
            matches!(self.task.borrow().as_ref(), Some(Task::Install(task)) if task.pause());
        if !paused {
            return;
        }

        let confirmed = show_dialog(
            Some(hwnd),
            tr("dialog.cancel_prompt"),
            tr("dialog.cancel_title"),
            DialogKind::Confirm,
        ) == win::IDYES;

        if let Some(Task::Install(task)) = self.task.borrow().as_ref() {
            task.answer_cancel(confirmed);
        }
        if confirmed {
            let mut wizard = self.wizard.get();
            let action = wizard.cancelling();
            self.wizard.set(wizard);
            self.apply(hwnd, action);
        }
    }

    fn tick(&self, hwnd: HWND, timer: usize) {
        let mut wizard = self.wizard.get();
        if !matches!(wizard.page, Page::Progress(progress) if progress.timer == timer) {
            return;
        }
        let status = self.task.borrow_mut().as_mut().and_then(Task::poll);
        let Some((progress, result)) = status else {
            return;
        };
        if let Some(result) = result {
            self.task.replace(None);
            self.operation_finished(hwnd, timer, result);
            return;
        }
        self.animate_slideshow(hwnd);
        let action = wizard.update_progress(timer, progress);
        self.wizard.set(wizard);
        self.apply(hwnd, action);
    }

    fn animate_slideshow(&self, hwnd: HWND) {
        let Some(start) = self.slideshow_start.get() else {
            return;
        };
        let frame = self.painter.slide_frame(start.elapsed());
        if self.slide_frame.replace(frame) != frame
            && let Some(layout) = self.layout(hwnd)
        {
            // SAFETY: Repaint the image area of the live wizard on its UI thread.
            let _ = unsafe { InvalidateRect(Some(hwnd), Some(&layout.slideshow_area()), false) };
        }
    }

    fn operation_finished(&self, hwnd: HWND, timer: usize, result: WorkResult) {
        let mut wizard = self.wizard.get();
        let (action, directory_message) = match result {
            WorkResult::Install(Ok(package)) => {
                self.package.replace(Some(package));
                (wizard.operation_finished(timer, Outcome::Success), None)
            }
            WorkResult::Install(Err(InstallError::Cancelled)) => {
                (wizard.operation_finished(timer, Outcome::Cancelled), None)
            }
            WorkResult::Install(Err(InstallError::Directory(message))) => {
                (wizard.directory_failed(timer), Some(message))
            }
            WorkResult::Install(Err(InstallError::Failed(message)))
            | WorkResult::Uninstall(Err(message)) => {
                self.detail.replace(Some(HSTRING::from(message)));
                (wizard.operation_finished(timer, Outcome::Failure), None)
            }
            WorkResult::Uninstall(Ok(())) => {
                self.detail.replace(
                    self.removal
                        .as_ref()
                        .and_then(|removal| removal.cleanup_warning.clone()),
                );
                (wizard.operation_finished(timer, Outcome::Success), None)
            }
        };
        self.slideshow_start.set(None);
        self.slide_frame.set(None);
        self.wizard.set(wizard);
        self.apply(hwnd, action);
        if let Some(message) = directory_message.filter(|_| action != Action::None) {
            self.show_directory_error(hwnd, &message);
        }
    }

    fn start_operation(&self, hwnd: HWND, timer: usize) -> IntegrationResult<Task> {
        let interval = if self.slideshow_start.get().is_some() {
            SLIDESHOW_FRAME_INTERVAL_MS
        } else {
            TIMER_INTERVAL_MS
        };
        // SAFETY: The progress timer belongs to the wizard window on this thread.
        if unsafe { win::SetTimer(Some(hwnd), timer, interval, None) } == 0 {
            return Err(tr("window.start_progress").to_owned());
        }
        if let Some(removal) = &self.removal {
            return removal.start().map(Task::Uninstall);
        }
        let edit = self
            .directory
            .get()
            .ok_or_else(|| tr("window.read_directory"))?;
        let bundle = self
            .bundle
            .clone()
            .ok_or_else(|| tr("app.missing_bundle").to_owned())?;
        InstallTask::start(edit.path(), bundle)
            .map(Task::Install)
            .map_err(|error| i18n::error("window.start_task", error))
    }

    fn finish_installation(&self, hwnd: HWND, options: CompletionOptions) {
        let result = self
            .package
            .borrow()
            .as_ref()
            .ok_or_else(|| tr("window.read_package").to_owned())
            .and_then(|package| package.apply_choices(options));
        if let Err(error) = result {
            let message = format!("{error}\n{}", tr("dialog.check_options"));
            show_dialog(
                Some(hwnd),
                &message,
                tr("page.success"),
                DialogKind::Warning,
            );
            return;
        }
        self.apply(hwnd, Action::Close);
    }

    fn apply(&self, hwnd: HWND, action: Action) {
        // SAFETY: Timer requests and messages are confined to this live window on its UI thread.
        unsafe {
            match action {
                Action::None => return,
                Action::Close => {
                    let _ = win::PostMessageW(Some(hwnd), win::WM_CLOSE, WPARAM(0), LPARAM(0));
                    return;
                }
                Action::Finish(options) => {
                    self.finish_installation(hwnd, options);
                    return;
                }
                Action::RepaintProgress => {
                    if let Some(layout) = self.layout(hwnd) {
                        let area = RECT {
                            top: layout.progress_label().top,
                            ..layout.progress_track()
                        };
                        let _ = InvalidateRect(Some(hwnd), Some(&area), false);
                    }
                    return;
                }
                Action::Start(timer) => {
                    self.detail.replace(None);
                    self.package.replace(None);
                    self.slideshow_start
                        .set(self.painter.has_animation().then(Instant::now));
                    self.slide_frame
                        .set(self.painter.slide_frame(Duration::ZERO));
                    self.show_page(hwnd);
                    match self.start_operation(hwnd, timer) {
                        Ok(task) => {
                            self.task.replace(Some(task));
                        }
                        Err(message) => {
                            let result = if self.removal.is_some() {
                                WorkResult::Uninstall(Err(message))
                            } else {
                                WorkResult::Install(Err(InstallError::Failed(message)))
                            };
                            self.operation_finished(hwnd, timer, result);
                        }
                    }
                    return;
                }
                Action::StopTimer(timer) => {
                    let _ = win::KillTimer(Some(hwnd), timer);
                }
                Action::ShowPage => {}
            }
        }
        self.show_page(hwnd);
    }
}

fn create_button(parent: HWND, instance: HINSTANCE, button: Button) -> Result<HWND> {
    // SAFETY: The HWND belongs to this thread and `hmenu` carries the child control identifier.
    unsafe {
        let hwnd = win::CreateWindowExW(
            win::WINDOW_EX_STYLE::default(),
            w!("BUTTON"),
            w!(""),
            win::WS_CHILD | win::WS_TABSTOP | win::WINDOW_STYLE(win::BS_OWNERDRAW as u32),
            0,
            0,
            0,
            0,
            Some(parent),
            Some(win::HMENU(button as usize as *mut _)),
            Some(instance),
            None,
        )?;
        SetWindowSubclass(hwnd, Some(button_proc), 1, 0).ok()?;
        Ok(hwnd)
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Win32 supplies the message payloads. The state belongs to `run` and outlives the HWND.
    unsafe {
        if message == win::WM_NCCREATE {
            let create = &*(lparam.0 as *const win::CREATESTRUCTW);
            win::SetWindowLongPtrW(hwnd, win::GWLP_USERDATA, create.lpCreateParams as _);
        }
        let state =
            (win::GetWindowLongPtrW(hwnd, win::GWLP_USERDATA) as *const WizardWindow).as_ref();
        let Some(state) = state else {
            return win::DefWindowProcW(hwnd, message, wparam, lparam);
        };
        match message {
            win::WM_NCCALCSIZE => return LRESULT(0),
            win::WM_NCACTIVATE => return win::DefWindowProcW(hwnd, message, wparam, LPARAM(-1)),
            win::WM_SETFOCUS => {
                state.focus_action();
                return LRESULT(0);
            }
            win::WM_NCHITTEST => {
                let mut point = POINT {
                    x: i32::from(lparam.0 as i16),
                    y: i32::from((lparam.0 >> 16) as i16),
                };
                if ScreenToClient(hwnd, &mut point).as_bool()
                    && let Some(layout) = state.layout(hwnd)
                {
                    if (0..layout.px(TITLE_BAR_HEIGHT)).contains(&point.y)
                        && (0..layout.button(Button::Minimize).left).contains(&point.x)
                    {
                        return LRESULT(win::HTCAPTION as isize);
                    }
                    if (0..layout.client.right).contains(&point.x)
                        && (0..layout.client.bottom).contains(&point.y)
                    {
                        return LRESULT(win::HTCLIENT as isize);
                    }
                }
            }
            win::WM_SIZE if wparam.0 != win::SIZE_MINIMIZED as usize => state.place_controls(hwnd),
            win::WM_DPICHANGED => {
                state.dpi.set((wparam.0 >> 16) as u16 as u32);
                if let Some(edit) = state.directory.get() {
                    edit.set_dpi(state.dpi.get());
                }
                let bounds = &*(lparam.0 as *const RECT);
                let _ = win::SetWindowPos(
                    hwnd,
                    None,
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    win::SWP_NOZORDER | win::SWP_NOACTIVATE,
                );
                state.place_controls(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            WM_APP_THEME_CHANGED => {
                if let Some(watch) = state.theme_watch.borrow().as_ref() {
                    let _ = watch.arm();
                }
                state.refresh_theme(hwnd);
                return LRESULT(0);
            }
            win::WM_SETTINGCHANGE | win::WM_THEMECHANGED => state.refresh_theme(hwnd),
            win::WM_ERASEBKGND => return LRESULT(1),
            win::WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                if !dc.is_invalid()
                    && let Some(layout) = state.layout(hwnd)
                {
                    let detail = state.detail.borrow();
                    let _ = state.painter.page(
                        dc,
                        layout,
                        detail.as_ref(),
                        state.removal.as_ref().map(|removal| &removal.location),
                        state.slide_frame.get(),
                        state.palette(),
                    );
                }
                let _ = EndPaint(hwnd, &paint);
                return LRESULT(0);
            }
            win::WM_DRAWITEM => {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_BUTTON
                    && let Some(button) = Button::from_id(item.CtlID as u16)
                    && let Some(layout) = state.layout(hwnd)
                {
                    let hovered = win::GetWindowLongPtrW(item.hwndItem, win::GWLP_USERDATA) != 0;
                    let _ = state
                        .painter
                        .button(item, layout, button, hovered, state.palette());
                    return LRESULT(1);
                }
            }
            win::WM_CTLCOLOREDIT
                if state
                    .directory
                    .get()
                    .is_some_and(|edit| edit.hwnd.0 as isize == lparam.0) =>
            {
                let dc = HDC(wparam.0 as *mut _);
                let palette = state.palette();
                let background = color_ref(palette.field);
                SetTextColor(dc, color_ref(palette.text));
                SetBkColor(dc, background);
                SetDCBrushColor(dc, background);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            win::WM_COMMAND if wparam.0 as u16 == EDIT_ID => {
                let notification = (wparam.0 >> 16) as u32;
                if matches!(notification, win::EN_SETFOCUS | win::EN_KILLFOCUS) {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            win::WM_COMMAND if (wparam.0 >> 16) as u16 == win::BN_CLICKED as u16 => {
                if let Some(button) = Button::from_id(wparam.0 as u16) {
                    state.click(hwnd, button);
                    return LRESULT(0);
                }
            }
            win::WM_TIMER
                if wparam.0 == LOADING_TIMER && state.wizard.get().page == Page::Loading =>
            {
                if state
                    .artwork_worker
                    .borrow()
                    .as_ref()
                    .is_some_and(JoinHandle::is_finished)
                {
                    state.finish_loading(hwnd);
                }
                return LRESULT(0);
            }
            win::WM_TIMER => {
                state.tick(hwnd, wparam.0);
                return LRESULT(0);
            }
            win::WM_CLOSE if matches!(state.wizard.get().page, Page::Progress(_)) => {
                if state.wizard.get().flow == Flow::Install {
                    state.confirm_cancel(hwnd);
                }
                return LRESULT(0);
            }
            win::DM_GETDEFID => {
                return LRESULT(Button::preferred(state.wizard.get()).map_or(0, |button| {
                    ((win::DC_HASDEFID << 16) | button as u32) as isize
                }));
            }
            win::WM_DESTROY => {
                drop(state.theme_watch.take());
                match state.wizard.get().page {
                    Page::Loading => {
                        let _ = win::KillTimer(Some(hwnd), LOADING_TIMER);
                    }
                    Page::Progress(progress) => {
                        let _ = win::KillTimer(Some(hwnd), progress.timer);
                    }
                    _ => {}
                }
                win::PostQuitMessage(0);
                return LRESULT(0);
            }
            win::WM_NCDESTROY => {
                win::SetWindowLongPtrW(hwnd, win::GWLP_USERDATA, 0);
            }
            _ => {}
        }
        win::DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: The subclass runs on the button's creating thread and only tracks that HWND.
    unsafe {
        match message {
            win::WM_MOUSEMOVE if win::GetWindowLongPtrW(hwnd, win::GWLP_USERDATA) == 0 => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut track).is_ok() {
                    win::SetWindowLongPtrW(hwnd, win::GWLP_USERDATA, 1);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            WM_MOUSELEAVE => {
                win::SetWindowLongPtrW(hwnd, win::GWLP_USERDATA, 0);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            win::WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(button_proc), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}
