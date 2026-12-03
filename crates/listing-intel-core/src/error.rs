//! Error type for every public core operation.

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("http client error: {0}")]
    Client(#[source] reqwest::Error),

    #[error("network error for {url}: {source}")]
    Network {
        url: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("HTTP {status} from {url}")]
    Http { status: u16, url: String },

    #[error("bad response from {url}: {message}")]
    BadResponse { url: String, message: String },

    #[error("no parcel matched for {address} (geocoder coordinates: {lat}, {lon})")]
    NoParcel { address: String, lat: f64, lon: f64 },

    #[error("no parcel matched for {address}")]
    NoParcelNoCoordinates { address: String },

    #[error("no parcel matched for {address}: several candidates: {candidates}")]
    NoParcelAmbiguous { address: String, candidates: String },

    #[error(
        "no parcel matched for {address} in {town}; the resolver will not use a parcel in another town"
    )]
    NoParcelInTown { address: String, town: String },

    #[error("no offline fixture is registered for address: {0}")]
    NoFixture(String),

    #[error("no PTT archive found for year {0}")]
    NoArchive(u16),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("xml parse error: {0}")]
    Xml(String),

    #[error("toml parse error: {0}")]
    Toml(String),

    #[error("bad input: {0}")]
    BadInput(String),

    #[error("every market source failed: {0}")]
    MarketUnavailable(String),

    #[error("town record gap: {0}")]
    TownGap(String),

    #[error("{page} SPAN mismatch: expected {expected}, found {found}")]
    PasteSpanMismatch {
        page: String,
        expected: String,
        found: String,
    },

    #[error("spreadsheet error: {0}")]
    Xlsx(#[from] calamine::Error),
}

impl Error {
    /// Exit code per the CLI contract: 0 ok, 2 bad input, 3 network, 4 no match.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::NoParcel { .. }
            | Self::NoParcelNoCoordinates { .. }
            | Self::NoParcelAmbiguous { .. }
            | Self::NoParcelInTown { .. }
            | Self::NoFixture(_)
            | Self::NoArchive(_)
            | Self::TownGap(_) => 4,
            Self::Client(_)
            | Self::Network { .. }
            | Self::Http { .. }
            | Self::BadResponse { .. }
            | Self::MarketUnavailable(_) => 3,
            Self::Io(_)
            | Self::Json(_)
            | Self::Zip(_)
            | Self::Xml(_)
            | Self::Toml(_)
            | Self::BadInput(_)
            | Self::PasteSpanMismatch { .. }
            | Self::Xlsx(_) => 2,
        }
    }
}
