use crate::app::{ConfigField, Tab};
use crate::explorer::ExplorerAction;

/// Sections of the Data detail view. Each has its own table.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DataSection {
    #[default]
    Timing,
    Delivery,
    Source,
    Fields,
}

/// Contract payload whose evidence the operator is inspecting.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DataSource {
    #[default]
    Simulation,
    Particles,
    Benchmark,
    Run,
    Process,
}

/// Every user intent the TUI understands. Input mapping produces these;
/// App actions are applied by [`crate::app::App::update`]. The terminal host owns view lifetime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Swallows a click (e.g. inside a popup) without doing anything.
    Noop,
    Quit,
    NewView,
    NextView,
    ToggleHelp,
    ToggleInspector,
    ShowDataDetails(bool),
    ShowDataSection(DataSection),
    ShowDataSource(DataSource),
    InspectRefresh,
    InspectSource,
    InspectSelect(usize),
    InspectScroll(i16),
    CycleTheme(i32),
    TogglePrimaryTheme,
    CloseOverlay,
    /// Pointer moved; drives hover styling.
    Hover(u16, u16),
    NextTab,
    PrevTab,
    GoTo(Tab),

    /// Contextual navigation within the current tab.
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// Select a row in the current tab's primary list.
    SelectRow(usize),
    ScrollTo(usize),

    // simulation
    CreateSession,
    DestroySession,
    RecreateSession,
    ToggleRun,
    Step(u32),
    ResetSession,
    FocusField(ConfigField),
    AdjustField(ConfigField, i32),

    // benchmarks
    RunBench,
    CancelBench,
    AdjustSamples(i32),
    AdjustWarmup(i32),
    AdjustItersPerSample(i32),

    // logs
    SetLogLevel(light_contracts::LogLevel),
    CycleLogLevel,
    ToggleFollow,
    ClearLogs,

    // particles
    Explore(ExplorerAction),
}
