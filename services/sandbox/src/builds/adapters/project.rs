//! The bindings of a project's component at build: its `manifest` export, and a connector import
//! that stops the component, since nothing is granted while its manifest is read.

wasmtime::component::bindgen!({
    path: "../../contracts/external/tool.wit",
    world: "project",
    imports: { default: trappable },
});

pub use self::xor::tool::connector::{Answer, Host};

/// Why a component stopped when it reached its connector while its manifest was read.
pub const CONNECTOR_REACHED: &str =
    "the manifest reached the connector, which nothing may call at build";

/// The state of a build's store: nothing but the limits of its memory.
pub struct BuildHost {
    pub limits: wasmtime::StoreLimits,
}

impl Host for BuildHost {
    fn call(&mut self, _: String, _: String) -> wasmtime::Result<Result<Answer, String>> {
        Err(wasmtime::Error::msg(CONNECTOR_REACHED))
    }
}
