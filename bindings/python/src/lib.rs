use pyo3::{
    exceptions::{PyRuntimeError, PyValueError},
    prelude::*,
};

#[pyfunction]
fn compile_profile(selector: &str) -> PyResult<String> {
    let profile = inference_engine::compile_profile(selector)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    serde_json::to_string(&profile).map_err(|error| PyRuntimeError::new_err(error.to_string()))
}

#[pyfunction]
fn profiles() -> Vec<&'static str> {
    // bounded: the built-in profile catalogue is finite and independent of graph size.
    inference_engine::profiles().collect()
}

#[pyfunction]
fn rule_sets() -> Vec<&'static str> {
    // bounded: the rule blocks are finite and independent of graph size.
    inference_engine::rule_sets().collect()
}

#[pyfunction]
fn default_rule_sets() -> Vec<&'static str> {
    inference_engine::DEFAULT_RULE_SETS.to_vec()
}

#[pyfunction]
fn run_cli(py: Python<'_>, args: Vec<String>) -> u8 {
    py.detach(move || inference_engine::cli::run(args.into_iter().map(Into::into).collect()))
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add_function(wrap_pyfunction!(compile_profile, module)?)?;
    module.add_function(wrap_pyfunction!(profiles, module)?)?;
    module.add_function(wrap_pyfunction!(rule_sets, module)?)?;
    module.add_function(wrap_pyfunction!(default_rule_sets, module)?)?;
    module.add_function(wrap_pyfunction!(run_cli, module)?)?;
    Ok(())
}
