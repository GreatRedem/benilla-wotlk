//! In place of tracing-wasm, which writes every line and every span into the browser's performance
//! timeline too, where nothing takes them out again. Here a line goes to the client's error output,
//! as it does natively, and `web/page/worker.js` has the last of them.

use std::fmt::{self, Write};

use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

#[derive(Default)]
pub struct WASMLayerConfig(());

pub struct WASMLayer(());

impl WASMLayer {
    pub fn new(_: WASMLayerConfig) -> Self {
        Self(())
    }
}

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, " {value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

impl<S: Subscriber> Layer<S> for WASMLayer {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let about = event.metadata();
        let mut line = Line(format!("{} {}:", about.level(), about.target()));
        event.record(&mut line);
        eprintln!("{}", line.0);
    }
}
