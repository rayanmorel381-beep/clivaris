//! The headless frame runs the same layout as the interactive terminal.
use crate::screen::Frame;

use crate::config::Config;
use crate::params::ParamSet;
use crate::patch::PatchKind;
use crate::telemetry::LogBus;
use crate::ui::app::App;

use crate::util::TempDir;

pub struct Ctx<S = ()> {
    pub dir: TempDir,
    pub app: App<S>,
    pub params: ParamSet<std::alloc::System>,
    pub bus: LogBus<std::alloc::System, Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>>,
    pub patches: Vec<crate::patch::Patch>,
    pub summary: Vec<(std::path::PathBuf, PatchKind, usize, usize)>,
    pub terminal: Frame,
}

pub fn ctx<S: crate::ui::app::Presentation + Default>(w: u16, h: u16) -> Ctx<S> {
    let dir = TempDir::new();
    let app = App::with_state(dir.path().to_path_buf(), "modèle-de-test".into(), S::default());
    let cfg = Config::<std::alloc::System>::default();
    let params = if app.state.plain_console() {
        crate::platform::parameters(&cfg,&[],dir.path(),"modèle-de-test",false)
    } else {
        crate::platform::parameters(&cfg,&[],dir.path(),"modèle-de-test",true)
    };
    let bus = crate::platform::log_bus(500).unwrap();
    crate::platform::seed_params(&bus,&cfg,&["clivaris".into()],dir.path(),"modèle-de-test",&params);
    let terminal = Frame::new(w, h);
    Ctx {
        dir,
        app,
        params,
        bus,
        patches: vec![],
        summary: vec![],
        terminal,
    }
}

impl<S: crate::ui::app::Presentation> Ctx<S> {
    pub fn draw(&mut self) {
        let Ctx {
            app,
            params,
            bus,
            patches,
            summary,
            terminal,
            ..
        } = self;
        terminal
            .draw(|f| crate::ui::draw(f, app, summary, patches, params, bus))
            .unwrap();
    }

    pub fn buffer(&mut self) -> String {
        self.draw();
        self.terminal.cells().iter().map(|c| c.symbol()).collect()
    }
}
