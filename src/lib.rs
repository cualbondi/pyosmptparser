use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyType;

use osmptparser::{Options, Parser as LibParser, Report, Tags};

fn threads(num_threads_option: Option<usize>) -> usize {
    num_threads_option.unwrap_or_else(num_cpus::get)
}

/// osmptparser options from None (defaults), a dict or a JSON string
fn options(py: Python<'_>, options: Option<Bound<'_, PyAny>>) -> PyResult<Options> {
    let json = match options {
        None => return Ok(Options::default()),
        Some(o) => match o.extract::<String>() {
            Ok(text) => text,
            Err(_) => py.import("json")?.call_method1("dumps", (o,))?.extract()?,
        },
    };
    Options::from_json(&json).map_err(PyValueError::new_err)
}

/// a report as the dict of its JSON: {'checks': [...], 'issues': [...]}
fn report<'py>(py: Python<'py>, report: &Option<Report>) -> PyResult<Bound<'py, PyAny>> {
    match report {
        None => Ok(py.None().into_bound(py)),
        Some(r) => py
            .import("json")?
            .call_method1("loads", (r.to_json().to_string(),)),
    }
}

#[pyclass(dict)]
#[derive(Clone)]
struct Node {
    #[pyo3(get, set)]
    pub id: u64,
    pub tags: Tags,
    #[pyo3(get, set)]
    pub lon: f64,
    #[pyo3(get, set)]
    pub lat: f64,
    #[pyo3(get, set)]
    pub role: String,
}

impl From<osmptparser::Node> for Node {
    fn from(n: osmptparser::Node) -> Self {
        Node {
            id: n.id,
            tags: n.tags,
            lon: n.lon,
            lat: n.lat,
            role: n.role,
        }
    }
}

#[pymethods]
impl Node {
    #[getter(tags)]
    fn get_tags<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.tags.as_ref().into_pyobject(py)?.into_any())
    }

    fn __repr__(&self) -> String {
        format!(
            "Node(id={}, lon={}, lat={}, role={:?})",
            self.id, self.lon, self.lat, self.role
        )
    }
}

#[pyclass]
#[derive(Clone)]
struct ParseStatus {
    #[pyo3(get, set)]
    code: u64,
    #[pyo3(get, set)]
    detail: String,
}

#[pymethods]
impl ParseStatus {
    fn __repr__(&self) -> String {
        format!("ParseStatus(code={}, detail={:?})", self.code, self.detail)
    }
}

impl From<osmptparser::ParseStatus> for ParseStatus {
    fn from(status: osmptparser::ParseStatus) -> Self {
        ParseStatus {
            code: status.code(),
            detail: status.detail().to_string(),
        }
    }
}

#[pyclass(dict)]
struct PublicTransport {
    #[pyo3(get, set)]
    pub id: u64,
    pub tags: Tags,
    pub info: Tags,
    pub stops: Vec<Node>,
    pub geometry: Vec<Vec<(f64, f64)>>, // lon, lat
    pub checker: Option<Report>,
    pub converter: Option<Report>,
}

#[pymethods]
impl PublicTransport {
    #[getter(tags)]
    fn get_tags<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.tags.as_ref().into_pyobject(py)?.into_any())
    }

    #[getter(info)]
    fn get_info<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.info.as_ref().into_pyobject(py)?.into_any())
    }

    #[getter(stops)]
    fn get_stops(&self) -> Vec<Node> {
        self.stops.clone()
    }

    #[getter(geometry)]
    fn get_geometry<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.geometry.clone().into_pyobject(py)?.into_any())
    }

    /// PTv2 checks of the relation, None when the checker is off
    #[getter(checker)]
    fn get_checker<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        report(py, &self.checker)
    }

    /// workarounds applied to build the geometry, None when the converter is off
    #[getter(converter)]
    fn get_converter<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        report(py, &self.converter)
    }

    fn __repr__(&self) -> String {
        format!(
            "PublicTransport(id={}, name={:?})",
            self.id,
            self.tags.get("name").map(String::as_str).unwrap_or("")
        )
    }
}

#[pyclass(dict)]
struct Area {
    #[pyo3(get, set)]
    pub id: u64,
    #[pyo3(get, set)]
    pub id_type: String,
    pub tags: Tags,
    pub info: Tags,
    pub geometry: Vec<Vec<Vec<(f64, f64)>>>, // polygons -> rings -> (lon, lat)
    pub status: ParseStatus,
}

impl From<osmptparser::Area> for Area {
    fn from(a: osmptparser::Area) -> Self {
        Area {
            id: a.id,
            id_type: a.id_type.to_string(),
            tags: a.tags,
            info: a.info,
            geometry: a.geometry,
            status: a.parse_status.into(),
        }
    }
}

#[pymethods]
impl Area {
    #[getter(tags)]
    fn get_tags<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.tags.as_ref().into_pyobject(py)?.into_any())
    }

    #[getter(info)]
    fn get_info<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.info.as_ref().into_pyobject(py)?.into_any())
    }

    #[getter(geometry)]
    fn get_geometry<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.geometry.clone().into_pyobject(py)?.into_any())
    }

    #[getter(status)]
    fn get_status(&self) -> ParseStatus {
        self.status.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "Area(id={}{}, name={:?}, status={})",
            self.id_type,
            self.id,
            self.tags.get("name").map(String::as_str).unwrap_or(""),
            self.status.code
        )
    }
}

#[pyclass]
struct Parser {
    p: LibParser,
}

#[pymethods]
impl Parser {
    /// Parse the public transport v2 relations of a .pbf, OSM JSON or OSM XML file.
    /// `options` are the osmptparser options as a dict or a JSON string
    #[classmethod]
    #[pyo3(signature = (path, num_threads=None, options=None))]
    fn new_ptv2(
        _cls: &Bound<'_, PyType>,
        py: Python<'_>,
        path: String,
        num_threads: Option<usize>,
        options: Option<Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let n = threads(num_threads);
        let options = self::options(py, options)?;
        let p = py.detach(move || LibParser::new_ptv2(&path, n, &options))?;
        Ok(Parser { p })
    }

    /// Parse the administrative area relations of a .pbf file
    #[classmethod]
    #[pyo3(signature = (path, num_threads=None))]
    fn new_aa(
        _cls: &Bound<'_, PyType>,
        py: Python<'_>,
        path: String,
        num_threads: Option<usize>,
    ) -> PyResult<Self> {
        let n = threads(num_threads);
        let p = py.detach(move || LibParser::new_aa(&path, n))?;
        Ok(Parser { p })
    }

    /// Parse the relations and ways of a .pbf file matching an osmptparser tag filter
    /// (e.g. "route=bus,trolleybus&type=route")
    #[new]
    #[pyo3(signature = (path, filter, num_threads=None))]
    fn py_new(
        py: Python<'_>,
        path: String,
        filter: String,
        num_threads: Option<usize>,
    ) -> PyResult<Self> {
        let n = threads(num_threads);
        let p = py.detach(move || LibParser::new(&path, n, filter))?;
        Ok(Parser { p })
    }

    /// Build one PublicTransport per parsed relation, checked against PTv2 and converted to
    /// a linestring as the options given to `new_ptv2` say
    fn get_public_transports(&self, py: Python<'_>) -> Vec<PublicTransport> {
        let p = self.p.clone();
        py.detach(move || {
            p.get_public_transports()
                .into_iter()
                .map(|pt| PublicTransport {
                    id: pt.id,
                    tags: pt.tags,
                    info: pt.info,
                    stops: pt.stops.into_iter().map(Node::from).collect(),
                    geometry: pt.geometry,
                    checker: pt.checker,
                    converter: pt.converter,
                })
                .collect()
        })
    }

    /// Build one Area (multipolygon) per parsed relation plus one per parsed standalone
    /// closed way, bridging gaps up to the given tolerance in meters
    fn get_areas(&self, py: Python<'_>, gap: f64) -> Vec<Area> {
        let p = self.p.clone();
        py.detach(move || p.get_areas(gap).into_iter().map(Area::from).collect())
    }
}

/// Python bindings for osmptparser
#[pymodule]
fn pyosmptparser(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<Node>()?;
    m.add_class::<PublicTransport>()?;
    m.add_class::<Area>()?;
    m.add_class::<Parser>()?;
    m.add_class::<ParseStatus>()?;
    Ok(())
}
