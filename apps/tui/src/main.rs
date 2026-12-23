//! Light dashboard: the primary interface to the simulation.
//!
//! Architecture (one-way data flow):
//!   terminal event ─▶ input::map ─▶ Action ─▶ App::update ─▶ SimConnection / BenchClient
//!   SimConnection::poll + BenchClient::poll ─▶ App ─▶ views::render ─▶ frame + HitMap
//!
//! The app talks only to `dyn SimConnection` and `dyn BenchClient` from
//! `light_contracts`. The simulation backend and the bench runtime are
//! independent; both concrete implementations are chosen here and nowhere else.

#[cfg(not(target_os = "ios"))]
fn main() -> std::io::Result<()> {
    console::run()
}

#[cfg(target_os = "ios")]
fn main() -> std::process::ExitCode {
    eprintln!("Launch Light from the iOS app.");
    std::process::ExitCode::FAILURE
}

#[cfg(not(target_os = "ios"))]
mod console_presentation;

#[cfg(not(target_os = "ios"))]
mod console {
    use std::io::{self, IsTerminal};
    use std::net::SocketAddr;
    #[cfg(feature = "mock")]
    use std::panic;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    #[cfg(feature = "mock")]
    use light_bench::{BenchRuntime, Registry};
    #[cfg(feature = "mock")]
    use light_contracts::{BenchClient, SimClient, SimConfig};
    #[cfg(feature = "mock")]
    use light_mock::MockClient;
    #[cfg(feature = "mock")]
    use light_runtime::SimRuntime;
    use light_tui::reload;
    use ratatui::DefaultTerminal;
    use ratatui::crossterm::event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    };
    use ratatui::crossterm::execute;

    use crate::console_presentation::{Checkpoint, TitleMonitor};
    use light_tui::desktop::{
        Action, App, HitMap, RunState, Tab, Theme, map_terminal_event, render, run_launcher,
    };

    const DEFAULT_FPS: u32 = 30;
    const MAX_INPUT_EVENTS: usize = 64;
    const DEFAULT_SEED: u64 = 0x11_6487;
    const APP_POLL_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 120);
    /// Thread name used by `light_bench::BenchRuntime` for its worker.
    #[cfg(feature = "mock")]
    const BENCH_WORKER_THREAD: &str = "light-bench";

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum BenchSource {
        Mock,
        Builtin,
    }

    #[derive(Clone, Debug)]
    struct Args {
        show_launch: bool,
        smoke_bench: bool,
        with_session: bool,
        seed: u64,
        benches: BenchSource,
        fps: u32,
        snapshot_hz: u32,
        theme: Theme,
        connect: Option<SocketAddr>,
        tls_profile: Option<PathBuf>,
    }

    impl Args {
        fn peer(&self) -> bool {
            self.connect.is_some() || self.tls_profile.is_some()
        }
    }

    #[derive(Clone)]
    enum Attachment {
        Standalone,
        #[cfg(feature = "peer")]
        Peer(light_zenoh::Peer),
    }

    impl Attachment {
        fn open(args: &Args) -> io::Result<Self> {
            if let Some(profile) = &args.tls_profile {
                #[cfg(feature = "peer-tls")]
                return Ok(Self::Peer(tls_peer(profile)?));
                #[cfg(not(feature = "peer-tls"))]
                return Err(io::Error::other(format!(
                    "{} requires --features peer-tls",
                    profile.display()
                )));
            }
            if let Some(endpoint) = args.connect {
                #[cfg(feature = "peer")]
                return Ok(Self::Peer(light_zenoh::Peer::open(endpoint)?));
                #[cfg(not(feature = "peer"))]
                return Err(io::Error::other(format!(
                    "Connecting to {endpoint} requires --features peer"
                )));
            }
            Ok(Self::Standalone)
        }
    }

    #[cfg(feature = "peer-tls")]
    fn tls_peer(path: &std::path::Path) -> io::Result<light_zenoh::Peer> {
        use std::io::Read;

        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Profile {
            endpoint: String,
            ca: PathBuf,
            cert: PathBuf,
            key: PathBuf,
        }

        let path = path.canonicalize()?;
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("profile has no directory"))?;
        let profile: Profile = serde_json::from_reader(std::fs::File::open(&path)?.take(8192))?;
        light_zenoh::Peer::open_tls(
            &profile.endpoint,
            &light_zenoh::TlsCredentials {
                ca_certificate: parent.join(profile.ca),
                certificate: parent.join(profile.cert),
                private_key: parent.join(profile.key),
            },
        )
    }

    type AppBuilder = fn(&Args, bool) -> io::Result<App>;
    #[cfg(feature = "mock")]
    const APP_BUILDER: Option<AppBuilder> = Some(build_mock_app);
    #[cfg(not(feature = "mock"))]
    const APP_BUILDER: Option<AppBuilder> = None;

    const USAGE: &str = "\
    light — Light simulation dashboard

    USAGE:
        light [--session] [--seed <n>] [--benches <mock|builtin>] [--fps <n>]
              [--snapshot-hz <n>] [--theme <name>]

    OPTIONS:
        No arguments       open the Light launch screen
        --session          open the lab directly with an idle mock session
        --connect <addr>   attach to a running Light peer (build with --features peer);
                           Ctrl+N opens another view, Ctrl+] switches, Ctrl+W closes
        --connect-tls <file> attach using a mutual TLS profile (build with peer-tls)
        --smoke-bench      run a mock benchmark and render its result without a terminal
        --seed <n>         seed for mock data (decimal or 0x-hex)
        --snapshot-hz <n>  maximum stepped-snapshot delivery rate, 1-120 Hz (default: 20)
        --theme <name>     paper (default), dark-lab, spectrum, blue, amber, sage, graphite;
                           press p for Paper / Dark or t / T to cycle palettes
        --fps <n>          UI target frames per second, 1-240 (default: 30);
                           independent of simulation/data generation rate
        --benches <set>    workloads loaded into the bench runtime:
                             mock     synthetic stand-in workloads (default)
                             builtin  registered benchmark workloads
        -h, --help         print this help
    ";

    fn parse_args() -> Result<Args, String> {
        parse_args_from(std::env::args().skip(1))
    }

    fn parse_args_from(arguments: impl IntoIterator<Item = String>) -> Result<Args, String> {
        let mut it = arguments.into_iter().peekable();
        let mut args = Args {
            show_launch: it.peek().is_none(),
            smoke_bench: false,
            with_session: false,
            seed: DEFAULT_SEED,
            benches: BenchSource::Mock,
            fps: DEFAULT_FPS,
            snapshot_hz: 20,
            theme: Theme::default(),
            connect: None,
            tls_profile: None,
        };
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--smoke-bench" => args.smoke_bench = true,
                "--session" => args.with_session = true,
                "--connect" => {
                    let value = it.next().ok_or("--connect requires an address")?;
                    args.connect = Some(
                        value
                            .parse()
                            .map_err(|_| format!("invalid peer address `{value}`; use IP:port"))?,
                    );
                }
                "--connect-tls" => {
                    args.tls_profile =
                        Some(it.next().ok_or("--connect-tls requires a profile")?.into());
                }
                "--theme" => {
                    let value = it.next().ok_or("--theme requires a value")?;
                    args.theme =
                        Theme::parse(&value).ok_or_else(|| format!("unknown theme `{value}`"))?;
                }
                "--snapshot-hz" => {
                    let value = it.next().ok_or("--snapshot-hz requires a value")?;
                    args.snapshot_hz = value
                        .parse()
                        .map_err(|error| format!("invalid --snapshot-hz `{value}`: {error}"))?;
                    if !(1..=120).contains(&args.snapshot_hz) {
                        return Err("--snapshot-hz must be between 1 and 120".into());
                    }
                }
                "--seed" => {
                    let v = it.next().ok_or("--seed requires a value")?;
                    let parsed = match v.strip_prefix("0x") {
                        Some(hex) => u64::from_str_radix(hex, 16),
                        None => v.parse(),
                    };
                    args.seed = parsed.map_err(|e| format!("invalid --seed `{v}`: {e}"))?;
                }
                "--fps" => {
                    let value = it.next().ok_or("--fps requires a value")?;
                    args.fps = value
                        .parse()
                        .map_err(|error| format!("invalid --fps `{value}`: {error}"))?;
                    if !(1..=240).contains(&args.fps) {
                        return Err("--fps must be between 1 and 240".into());
                    }
                }
                "--benches" => {
                    args.benches = match it.next().as_deref() {
                        Some("mock") => BenchSource::Mock,
                        Some("builtin") => BenchSource::Builtin,
                        Some(other) => return Err(format!("unknown --benches set `{other}`")),
                        None => return Err("--benches requires a value".into()),
                    };
                }
                "-h" | "--help" => return Err(String::new()),
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        if args.smoke_bench && args.benches != BenchSource::Mock {
            return Err("--smoke-bench requires --benches mock".into());
        }
        if args.connect.is_some() && args.tls_profile.is_some() {
            return Err("choose one of --connect or --connect-tls".into());
        }
        Ok(args)
    }

    pub fn run() -> io::Result<()> {
        let args = match parse_args() {
            Ok(a) => a,
            Err(msg) => {
                if !msg.is_empty() {
                    eprintln!("error: {msg}\n");
                }
                eprint!("{USAGE}");
                std::process::exit(if msg.is_empty() { 0 } else { 2 });
            }
        };

        let attachment = Attachment::open(&args)?;
        if args.smoke_bench {
            let mut app = build_app(&args, args.with_session, &attachment)?;
            return smoke_benchmark(&mut app);
        }
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err(io::Error::other(
                "Light needs an interactive terminal. For containers, use docker run --rm -it IMAGE.",
            ));
        }

        // The guard also restores partially initialized terminals and early errors.
        let _terminal_guard = TerminalGuard;
        let mut terminal = ratatui::try_init()?;
        #[cfg(feature = "mock")]
        isolate_worker_panics();
        execute!(io::stdout(), EnableMouseCapture)?;

        // Keep the launch screen independent of the simulation and benchmark workers.
        // Declining to enter the lab therefore requires no worker startup or shutdown.
        if args.show_launch && !run_launcher(&mut terminal)? {
            return Ok(());
        }

        let first = open_view(&args, &attachment)?;
        let (views, active) = match Checkpoint::load() {
            Ok(Some(state)) => state.apply(first, || open_view(&args, &attachment)),
            _ => (vec![first], 0),
        };
        run_terminal_loop(&mut terminal, &args, &attachment, views, active)
    }

    fn open_view(args: &Args, attachment: &Attachment) -> io::Result<App> {
        let mut app = build_app(args, args.with_session || args.show_launch, attachment)?;
        app.theme = args.theme;
        app.ui.target_fps = args.fps;
        if let Some(monitor) = light_tui::build_status::BuildMonitor::from_env()? {
            app.monitor_build(monitor);
        }
        Ok(app)
    }

    fn build_app(args: &Args, with_session: bool, attachment: &Attachment) -> io::Result<App> {
        match attachment {
            #[cfg(feature = "peer")]
            Attachment::Peer(peer) => {
                let clients = peer.attach()?;
                Ok(App::new(clients.sim, clients.bench))
            }
            Attachment::Standalone => APP_BUILDER.ok_or_else(|| {
                io::Error::other("No simulation provider is available. Build with `mock` or attach to a Light peer.")
            })?(args, with_session),
        }
    }

    #[cfg(feature = "mock")]
    fn build_mock_app(args: &Args, with_session: bool) -> io::Result<App> {
        let seed = args.seed;
        let sim = SimRuntime::spawn_with_snapshot_rate(
            args.snapshot_hz,
            move || -> Box<dyn SimClient> {
                if with_session {
                    Box::new(MockClient::with_session(seed, SimConfig::default()))
                } else {
                    Box::new(MockClient::new(seed))
                }
            },
        )?;
        let bench: Box<dyn BenchClient> = match args.benches {
            BenchSource::Mock => Box::new(BenchRuntime::named(
                "light-bench/mock",
                light_mock::bench_registry(seed),
            )),
            BenchSource::Builtin => Box::new(BenchRuntime::new(Registry::builtin())),
        };
        Ok(App::new(Box::new(sim), bench))
    }

    fn smoke_benchmark(app: &mut App) -> io::Result<()> {
        use ratatui::{Terminal, backend::TestBackend};

        let id = app
            .bench
            .selected()
            .ok_or_else(|| {
                io::Error::other("--smoke-bench requires a registered workload; use --benches mock")
            })?
            .id
            .clone();
        app.bench.config = light_contracts::BenchRunConfig {
            warmup_iters: 1,
            samples: 8,
            iters_per_sample: 1,
        };
        app.update(Action::GoTo(Tab::Benchmarks));
        app.update(Action::RunBench);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            app.tick();
            if let Some(record) = app.bench.records.get(&id) {
                match record.state {
                    RunState::Finished
                        if record.stats.as_ref().is_some_and(|stats| stats.count == 8)
                            && record.samples.len() == 8 =>
                    {
                        break;
                    }
                    RunState::Running => {}
                    state => {
                        return Err(io::Error::other(format!(
                            "unexpected benchmark result: {state:?}"
                        )));
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "mock benchmark did not complete",
                ));
            }
            thread::sleep(Duration::from_millis(1));
        }
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("in-memory backend");
        let mut hits = HitMap::default();
        terminal
            .draw(|frame| render(app, frame, &mut hits))
            .expect("in-memory backend");
        println!(
            "light bench smoke: {} {} {}-bit, mock workload, 8 samples, dashboard rendered",
            std::env::consts::OS,
            std::env::consts::ARCH,
            usize::BITS
        );
        Ok(())
    }

    struct TerminalGuard;
    impl Drop for TerminalGuard {
        fn drop(&mut self) {
            let _ = execute!(io::stdout(), DisableMouseCapture);
            ratatui::restore();
        }
    }

    /// Worker panic boundaries report failures through contracts, so they must not
    /// trigger the terminal-restoring hook installed by ratatui.
    #[cfg(feature = "mock")]
    fn isolate_worker_panics() {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !matches!(
                thread::current().name(),
                Some(BENCH_WORKER_THREAD | light_runtime::WORKER_THREAD)
            ) {
                previous(info);
            }
        }));
    }

    fn frame_interval(fps: u32) -> Duration {
        Duration::from_secs_f64(1.0 / f64::from(fps))
    }

    fn input_timeout(elapsed: Duration, interval: Duration, processed: usize) -> Option<Duration> {
        let remaining = interval.saturating_sub(elapsed);
        if processed >= MAX_INPUT_EVENTS || (processed != 0 && remaining.is_zero()) {
            None
        } else {
            Some(remaining)
        }
    }

    struct RunningView {
        app: Arc<Mutex<App>>,
        worker: Option<tokio::task::JoinHandle<()>>,
    }

    impl RunningView {
        fn new(app: App, runtime: Option<&tokio::runtime::Runtime>, interval: Duration) -> Self {
            let app = Arc::new(Mutex::new(app));
            let worker = runtime.map(|runtime| {
                let app = Arc::clone(&app);
                runtime.spawn(async move {
                    let mut clock = tokio::time::interval(interval);
                    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        clock.tick().await;
                        if let Ok(mut app) = app.try_lock() {
                            app.tick();
                        }
                    }
                })
            });
            Self { app, worker }
        }

        fn state(&self) -> io::Result<std::sync::MutexGuard<'_, App>> {
            self.app
                .lock()
                .map_err(|_| io::Error::other("view worker stopped"))
        }
    }

    impl Drop for RunningView {
        fn drop(&mut self) {
            if let Some(worker) = &self.worker {
                worker.abort();
            }
        }
    }

    fn run_terminal_loop(
        terminal: &mut DefaultTerminal,
        args: &Args,
        attachment: &Attachment,
        views: Vec<App>,
        mut active: usize,
    ) -> io::Result<()> {
        let mut hits = HitMap::default();
        let reload = reload::Signal::from_env();
        let title_monitor = TitleMonitor::from_env()?;
        let mut title = None;
        let mut opening: Option<Receiver<io::Result<App>>> = None;
        let interval = frame_interval(args.fps);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("light-view")
            .enable_time()
            .build()?;
        let mut views: Vec<_> = views
            .into_iter()
            .map(|app| RunningView::new(app, Some(&runtime), APP_POLL_INTERVAL))
            .collect();
        loop {
            if reload.requested()? {
                Checkpoint::save(views.iter().map(|view| view.app.as_ref()), active)?;
                break;
            }
            if let Some(worker) = &opening {
                match worker.try_recv() {
                    Ok(Ok(view)) => {
                        views.push(RunningView::new(view, Some(&runtime), APP_POLL_INTERVAL));
                        active = views.len() - 1;
                        opening = None;
                    }
                    Ok(Err(error)) => {
                        views[active].state()?.notify(
                            light_contracts::LogLevel::Error,
                            format!("Could not open view: {error}"),
                        );
                        opening = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => opening = None,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            let frame_start = Instant::now();
            if let Some(update) = title_monitor.as_ref().and_then(TitleMonitor::poll) {
                title = Some(update);
            }
            let count = views.len();
            {
                let view = &views[active];
                let mut app = view.state()?;
                if app.presentation_title != title {
                    app.presentation_title.clone_from(&title);
                }
                app.presentation_view = args.peer().then_some((active + 1, count));
                let render_start = Instant::now();
                terminal.draw(|frame| {
                    hits.clear();
                    render(&app, frame, &mut hits);
                })?;
                app.record_frame(render_start.elapsed());
            }

            // Bound input draining so a mouse/key flood cannot starve rendering.
            let mut closed = false;
            for index in 0..MAX_INPUT_EVENTS {
                let Some(timeout) = input_timeout(frame_start.elapsed(), interval, index) else {
                    break;
                };
                if !event::poll(timeout)? {
                    break;
                }
                let event = event::read()?;
                let mut view_action = None;
                if let Event::Key(key) = &event
                    && key.kind == KeyEventKind::Press
                    && key.modifiers.contains(KeyModifiers::CONTROL)
                    && args.peer()
                {
                    view_action = match key.code {
                        KeyCode::Char('n') => Some(Action::NewView),
                        // A legacy Unix tty encodes Ctrl+] as 0x1d, which Crossterm reports as Ctrl+5.
                        KeyCode::Char(']' | '5') => Some(Action::NextView),
                        KeyCode::Char('w') => Some(Action::Quit),
                        _ => None,
                    };
                }
                let mut app = views[active].state()?;
                match view_action.or_else(|| map_terminal_event(&app, &hits, event)) {
                    Some(Action::NewView) if opening.is_none() => {
                        let (sender, receiver) = mpsc::sync_channel(1);
                        let args = args.clone();
                        let attachment = attachment.clone();
                        thread::Builder::new()
                            .name("light-open-view".into())
                            .spawn(move || {
                                let _ = sender.send(open_view(&args, &attachment));
                            })?;
                        opening = Some(receiver);
                    }
                    Some(Action::NextView) if count > 1 => {
                        active = (active + 1) % count;
                        break;
                    }
                    Some(action) => app.update(action),
                    None => {}
                }
                if !app.running {
                    closed = true;
                    break;
                }
            }
            if closed {
                if count == 1 {
                    break;
                }
                views.remove(active);
                active = active.min(views.len() - 1);
            }
            thread::sleep(interval.saturating_sub(frame_start.elapsed()));
        }
        Ok(())
    }

    #[cfg(test)]
    mod args_tests {
        use super::*;

        fn parse(args: &[&str]) -> Result<Args, String> {
            parse_args_from(args.iter().map(|arg| (*arg).to_owned()))
        }

        #[test]
        fn only_default_interactive_entry_shows_the_launch_screen() {
            assert!(parse(&[]).unwrap().show_launch);
            for explicit in [&["--session"][..], &["--seed", "42"], &["--smoke-bench"]] {
                assert!(!parse(explicit).unwrap().show_launch, "{explicit:?}");
            }
        }

        #[test]
        fn ui_rate_defaults_and_valid_boundaries() {
            assert_eq!(parse(&[]).unwrap().fps, DEFAULT_FPS);
            for fps in [1, 30, 60, 120, 240] {
                assert_eq!(parse(&["--fps", &fps.to_string()]).unwrap().fps, fps);
                assert_eq!(
                    frame_interval(fps),
                    Duration::from_secs_f64(1.0 / f64::from(fps))
                );
            }
        }

        #[test]
        fn invalid_frame_rates_are_rejected() {
            for args in [
                vec!["--fps"],
                vec!["--fps", "0"],
                vec!["--fps", "241"],
                vec!["--fps", "-1"],
                vec!["--fps", "NaN"],
                vec!["--fps", "1.5"],
            ] {
                assert!(parse(&args).is_err(), "{args:?}");
            }
        }

        #[test]
        fn snapshot_rate_and_theme_options_are_independent_and_validated() {
            let args = parse(&["--fps", "60", "--snapshot-hz", "10", "--theme", "sage"]).unwrap();
            assert_eq!(args.fps, 60);
            assert_eq!(args.snapshot_hz, 10);
            assert_eq!(args.theme, Theme::Sage);
            for value in ["0", "121", "NaN", "-1"] {
                assert!(parse(&["--snapshot-hz", value]).is_err());
            }
            assert!(parse(&["--snapshot-hz"]).is_err());
            assert!(parse(&["--theme"]).is_err());
            assert!(parse(&["--theme", "unrecognized"]).is_err());
        }

        #[test]
        fn frame_rate_does_not_change_backend_options() {
            let args = parse(&[
                "--session",
                "--seed",
                "0x1234",
                "--fps",
                "60",
                "--benches",
                "builtin",
            ])
            .unwrap();
            assert!(args.with_session);
            assert_eq!(args.seed, 0x1234);
            assert_eq!(args.benches, BenchSource::Builtin);
            assert_eq!(args.fps, 60);
        }

        #[test]
        fn input_budget_preserves_frame_deadlines_and_handles_overruns() {
            let interval = frame_interval(60);
            assert_eq!(
                input_timeout(interval / 2, interval, 1),
                Some(interval - interval / 2)
            );
            assert_eq!(input_timeout(interval, interval, 1), None);
            assert_eq!(
                input_timeout(interval * 2, interval, 0),
                Some(Duration::ZERO)
            );
            assert_eq!(input_timeout(interval * 2, interval, 1), None);
            assert_eq!(
                input_timeout(Duration::ZERO, interval, MAX_INPUT_EVENTS),
                None
            );
        }
    }
}
