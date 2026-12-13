// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! The native module behind the `tmo` Python package. The package's
//! `__init__.py` wraps it in a friendlier API; structured results cross
//! as JSON strings, which it turns into Python values.

use pyo3::create_exception;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use tmo_wasm::{Opened, Typesetter};

create_exception!(
    _tmo,
    TmoError,
    PyValueError,
    "A TMO file could not be read or written."
);

fn err(e: impl std::fmt::Display) -> PyErr {
    TmoError::new_err(e.to_string())
}

fn bytes<'py>(py: Python<'py>, data: &[u8]) -> Bound<'py, PyBytes> {
    PyBytes::new(py, data)
}

/// An opened, verified document.
#[pyclass(frozen, module = "tmo._tmo")]
struct Document(Opened);

#[pymethods]
impl Document {
    #[new]
    #[pyo3(signature = (data, password=None))]
    fn new(py: Python<'_>, data: Vec<u8>, password: Option<&str>) -> PyResult<Self> {
        let opened = py.detach(|| Opened::open(data, password)).map_err(err)?;
        Ok(Document(opened))
    }

    fn page_count(&self) -> usize {
        self.0.page_count()
    }

    fn page_size(&self, index: usize) -> PyResult<(f64, f64)> {
        let [w, h] = self.0.page_size(index).map_err(err)?;
        Ok((w, h))
    }

    fn page_svg(&self, index: usize) -> PyResult<String> {
        self.0.page_svg(index).map_err(err)
    }

    fn text_layer_json(&self, index: usize) -> PyResult<String> {
        self.0.text_layer(index).map_err(err)
    }

    fn outline_json(&self) -> PyResult<String> {
        self.0.outline().map_err(err)
    }

    fn content_json(&self) -> PyResult<String> {
        self.0.content_json().map_err(err)
    }

    fn info_json(&self) -> String {
        self.0.info().to_owned()
    }

    fn plain_text(&self) -> String {
        self.0.plain_text()
    }

    fn image_data<'py>(&self, py: Python<'py>, id: u32) -> Option<Bound<'py, PyBytes>> {
        self.0.image_data(id).map(|d| bytes(py, &d))
    }

    fn image_type(&self, id: u32) -> Option<String> {
        self.0.image_type(id)
    }

    fn to_pdf<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyBytes>> {
        let pdf = py.detach(|| self.0.to_pdf(name)).map_err(err)?;
        Ok(bytes(py, &pdf))
    }
}

/// Typesets Markdown into `.tmo` files, keeping its fonts between builds.
#[pyclass(module = "tmo._tmo")]
struct Builder(Typesetter);

#[pymethods]
impl Builder {
    #[new]
    #[pyo3(signature = (default_font, font=None))]
    fn new(default_font: Vec<u8>, font: Option<Vec<u8>>) -> PyResult<Self> {
        Typesetter::new(default_font, font)
            .map(Builder)
            .map_err(err)
    }

    fn set_image(&mut self, name: &str, data: Vec<u8>, width: i32) -> bool {
        self.0.set_image(name, data, width)
    }

    fn build<'py>(
        &self,
        py: Python<'py>,
        markdown: &str,
        paper: &str,
        dir: &str,
        title: &str,
        author: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let out = py
            .detach(|| self.0.build(markdown, paper, dir, title, author))
            .map_err(err)?;
        Ok(bytes(py, &out))
    }
}

#[pyfunction]
fn is_encrypted(data: Vec<u8>) -> bool {
    tmo_core::TmoFile::parse(data).is_ok_and(|f| tmo_sign::is_encrypted(&f))
}

#[pyfunction]
fn encrypt<'py>(py: Python<'py>, data: Vec<u8>, password: &str) -> PyResult<Bound<'py, PyBytes>> {
    let out = py
        .detach(|| tmo_wasm::encrypt(data, password))
        .map_err(err)?;
    Ok(bytes(py, &out))
}

/// A new signing key: `(secret key text, public key base64, fingerprint)`.
#[pyfunction]
fn generate_key() -> PyResult<(String, String, String)> {
    let key = tmo_sign::SecretKey::generate().map_err(err)?;
    let public = key.public();
    Ok((
        key.to_text().to_string(),
        public.to_base64(),
        public.fingerprint(),
    ))
}

/// The fingerprint of a public key given in base64.
#[pyfunction]
fn fingerprint(public_key: &str) -> PyResult<String> {
    Ok(tmo_sign::PublicKey::from_base64(public_key)
        .map_err(err)?
        .fingerprint())
}

#[pyfunction]
#[pyo3(signature = (data, secret_key, signer=None, time=None))]
fn sign<'py>(
    py: Python<'py>,
    data: Vec<u8>,
    secret_key: &str,
    signer: Option<&str>,
    time: Option<&str>,
) -> PyResult<Bound<'py, PyBytes>> {
    let key = tmo_sign::SecretKey::from_text(secret_key).map_err(err)?;
    let time = time.map_or_else(tmo_sign::now_rfc3339, str::to_owned);
    let out = tmo_sign::sign(data, &key, signer, Some(&time)).map_err(err)?;
    Ok(bytes(py, &out))
}

fn import_json(r: Result<tmo_wasm::EditorImport, &'static str>) -> PyResult<String> {
    serde_json::to_string(&r.map_err(TmoError::new_err)?).map_err(err)
}

#[pyfunction]
#[pyo3(signature = (data, password=None))]
fn import_tmo(data: Vec<u8>, password: Option<&str>) -> PyResult<String> {
    import_json(tmo_wasm::tmo_import(&data, password))
}

#[pyfunction]
fn import_word(py: Python<'_>, data: Vec<u8>) -> PyResult<String> {
    import_json(py.detach(|| tmo_wasm::word_import(&data)))
}

#[pyfunction]
fn import_pdf(py: Python<'_>, data: Vec<u8>) -> PyResult<String> {
    import_json(py.detach(|| tmo_wasm::pdf_import(&data)))
}

#[pyfunction]
fn import_html(py: Python<'_>, data: Vec<u8>) -> PyResult<String> {
    import_json(py.detach(|| tmo_wasm::html_import(&data)))
}

#[pymodule]
fn _tmo(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("TmoError", m.py().get_type::<TmoError>())?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<Document>()?;
    m.add_class::<Builder>()?;
    m.add_function(wrap_pyfunction!(is_encrypted, m)?)?;
    m.add_function(wrap_pyfunction!(encrypt, m)?)?;
    m.add_function(wrap_pyfunction!(generate_key, m)?)?;
    m.add_function(wrap_pyfunction!(fingerprint, m)?)?;
    m.add_function(wrap_pyfunction!(sign, m)?)?;
    m.add_function(wrap_pyfunction!(import_tmo, m)?)?;
    m.add_function(wrap_pyfunction!(import_word, m)?)?;
    m.add_function(wrap_pyfunction!(import_pdf, m)?)?;
    m.add_function(wrap_pyfunction!(import_html, m)?)?;
    Ok(())
}
