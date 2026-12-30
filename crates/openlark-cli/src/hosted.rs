//! Fixed hosted origins. Never infer a credential's destination from the locale
//! or move it to a different region after a transport failure.
use crate::error::CliResult;
use clap::ValueEnum;
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{json, Value};
use std::{io::Read, time::Duration};

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Region {
    /// Chinese mainland (ol.zseven.cn)
    Cn,
    /// Global (ol.zseven.tech)
    Global,
}

impl Region {
    pub fn origin(self) -> &'static str {
        match self {
            Self::Cn => "https://ol.zseven.cn",
            Self::Global => "https://ol.zseven.tech",
        }
    }

    pub fn parse_host(server: &str) -> Option<Self> {
        let base = server.strip_suffix('/').unwrap_or(server);
        let base = base.strip_suffix("/api").unwrap_or(base);
        match base {
            "cn" | "ol.zseven.cn" | "https://ol.zseven.cn" => Some(Self::Cn),
            "global" | "ol.zseven.tech" | "https://ol.zseven.tech" => Some(Self::Global),
            _ => None,
        }
    }

    // Resolve once at process startup. A configured self-host cannot be
    // overridden with a flag, including when launching the stdio bridge.
    pub fn resolve(region: Option<Self>, server: Option<&str>) -> CliResult<Option<&str>> {
        let hosted = server.and_then(Self::parse_host);
        if region.is_some() && server.is_some() && region != hosted {
            return Err("--region conflicts with --server or OPENLARK_SERVER".into());
        }
        Ok(region.or(hosted).map(Self::origin).or(server))
    }

    /// Probe the anonymous session endpoint without cookies, bearer or redirects.
    pub fn health(self) -> CliResult<Value> {
        const ERROR: &str = "Hosted session check failed";
        let client = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| ERROR)?;
        let response = client
            .get(format!("{}/api/cloud/session", self.origin()))
            .header("X-OpenLark-Client", "web")
            .header("Cache-Control", "no-store")
            .send()
            .map_err(|_| ERROR)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(ERROR.into());
        }
        let mut data = Vec::new();
        response
            .take(4097)
            .read_to_end(&mut data)
            .map_err(|_| ERROR)?;
        if data.len() > 4096
            || serde_json::from_slice::<Value>(&data)
                .ok()
                .and_then(|v| v.get("account").map(Value::is_null))
                != Some(true)
        {
            return Err(ERROR.into());
        }
        Ok(json!({"status":"ok","server":self.origin(),"hosted":true}))
    }
}

#[cfg(test)]
mod tests {
    use super::Region::{self, Cn, Global};

    #[test]
    fn fixed_origins_preserve_self_host_and_reject_conflicts() {
        for (short, host, region) in [
            ("cn", "ol.zseven.cn", Cn),
            ("global", "ol.zseven.tech", Global),
        ] {
            let url = format!("https://{host}");
            let api = format!("{url}/api/");
            for value in [short, host, &url, &api] {
                assert_eq!(
                    Region::resolve(None, Some(value)).unwrap(),
                    Some(url.as_str())
                );
                assert_eq!(
                    Region::resolve(Some(region), Some(value)).unwrap(),
                    Some(url.as_str())
                );
            }
            assert_eq!(
                Region::resolve(Some(region), None).unwrap(),
                Some(url.as_str())
            );
            for invalid in [
                "",
                "https://private.example",
                "ol.zseven.cn.example",
                "http://ol.zseven.cn",
                "https://ol.zseven.tech/?token=x",
            ] {
                assert!(Region::resolve(Some(region), Some(invalid)).is_err());
            }
        }
        assert!(Region::resolve(Some(Global), Some("cn")).is_err());
        assert_eq!(Region::resolve(None, None).unwrap(), None);
        let url = Some("https://self.example/api");
        assert_eq!(Region::resolve(None, url).unwrap(), url);
    }
}
