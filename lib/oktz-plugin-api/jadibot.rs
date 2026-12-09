use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoJadibot {
    pub owner: String,
    pub number: String,
    pub scope: String,
    pub online: bool,
    pub uptime_secs: u64,
}

pub trait JadibotControl: Send + Sync + fmt::Debug {
    fn jadibot_start(
        &self,
        owner: &str,
        number: &str,
        code: &str,
        chat: &str,
        sock: Arc<dyn crate::sock::Sock>,
    ) -> Result<String, String>;
    fn jadibot_cancel(&self, owner: &str, number: &str) -> Result<bool, String>;
    fn jadibot_info(&self, owner: Option<&str>) -> Vec<InfoJadibot>;
    fn jadibot_set_limit(&self, n: usize) -> Result<(), String>;
    fn jadibot_stop(&self, scope: &str) -> Result<(), String>;
    fn jadibot_scopes(&self, owner: &str) -> Vec<String>;
    fn jadibot_limit(&self) -> usize {
        0
    }
}

#[derive(Debug)]
pub struct JadibotMati;

impl JadibotControl for JadibotMati {
    fn jadibot_start(
        &self,
        _owner: &str,
        _number: &str,
        _code: &str,
        _chat: &str,
        _sock: Arc<dyn crate::sock::Sock>,
    ) -> Result<String, String> {
        Err("jadibot tidak tersedia".into())
    }

    fn jadibot_cancel(&self, _owner: &str, _number: &str) -> Result<bool, String> {
        Err("jadibot tidak tersedia".into())
    }

    fn jadibot_info(&self, _owner: Option<&str>) -> Vec<InfoJadibot> {
        Vec::new()
    }

    fn jadibot_set_limit(&self, _n: usize) -> Result<(), String> {
        Err("jadibot tidak tersedia".into())
    }

    fn jadibot_stop(&self, _scope: &str) -> Result<(), String> {
        Err("jadibot tidak tersedia".into())
    }

    fn jadibot_scopes(&self, _owner: &str) -> Vec<String> {
        Vec::new()
    }

    fn jadibot_limit(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sock::SockMati;
    use std::sync::Arc;

    #[test]
    fn jadibot_mati_selalu_error() {
        let api = JadibotMati;
        assert!(
            api.jadibot_start(
                "6281",
                "6282",
                "OKTZZLAH",
                "6281@s.whatsapp.net",
                Arc::new(SockMati)
            )
            .is_err()
        );
        assert!(api.jadibot_cancel("6281", "6282").is_err());
        assert!(api.jadibot_stop("main:jadibot:6281:6282").is_err());
        assert!(api.jadibot_set_limit(8).is_err());
        assert!(api.jadibot_info(None).is_empty());
        assert!(api.jadibot_scopes("6281").is_empty());
    }
}
