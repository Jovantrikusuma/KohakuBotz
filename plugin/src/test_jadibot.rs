//! Stub `JadibotControl` dan `Sock` untuk test plugin jadibot.

use oktz_plugin_api::{AdaWhatsapp, AksiPeserta, InfoJadibot, JadibotControl, Sock, SockError};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug)]
pub(crate) struct StubJadibot {
    pub dimulai: Mutex<Vec<(String, String, String)>>,
    pub dihentikan: Mutex<Vec<String>>,
    pub limit: Mutex<usize>,
    pub info: Mutex<Vec<InfoJadibot>>,
    pub scopes: Mutex<HashMap<String, Vec<String>>>,
    pub hasil_start: Mutex<Result<String, String>>,
    pub dibatalkan: Mutex<Vec<(String, String)>>,
    pub hasil_cancel: Mutex<Result<bool, String>>,
}

impl Default for StubJadibot {
    fn default() -> Self {
        Self {
            dimulai: Mutex::new(Vec::new()),
            dihentikan: Mutex::new(Vec::new()),
            limit: Mutex::new(0),
            info: Mutex::new(Vec::new()),
            scopes: Mutex::new(HashMap::new()),
            hasil_start: Mutex::new(Ok("OKTZZLAH".into())),
            dibatalkan: Mutex::new(Vec::new()),
            hasil_cancel: Mutex::new(Ok(true)),
        }
    }
}

impl JadibotControl for StubJadibot {
    fn jadibot_start(
        &self,
        owner: &str,
        number: &str,
        code: &str,
        _chat: &str,
        _sock: std::sync::Arc<dyn Sock>,
    ) -> Result<String, String> {
        self.dimulai.lock().unwrap().push((
            owner.to_string(),
            number.to_string(),
            code.to_string(),
        ));
        self.hasil_start.lock().unwrap().clone()
    }

    fn jadibot_cancel(&self, owner: &str, number: &str) -> Result<bool, String> {
        self.dibatalkan
            .lock()
            .unwrap()
            .push((owner.to_string(), number.to_string()));
        self.hasil_cancel.lock().unwrap().clone()
    }

    fn jadibot_info(&self, owner: Option<&str>) -> Vec<InfoJadibot> {
        self.info
            .lock()
            .unwrap()
            .iter()
            .filter(|i| owner.is_none_or(|o| o == i.owner))
            .cloned()
            .collect()
    }

    fn jadibot_set_limit(&self, n: usize) -> Result<(), String> {
        *self.limit.lock().unwrap() = n;
        Ok(())
    }

    fn jadibot_stop(&self, scope: &str) -> Result<(), String> {
        self.dihentikan.lock().unwrap().push(scope.to_string());
        Ok(())
    }

    fn jadibot_scopes(&self, owner: &str) -> Vec<String> {
        if let Some(s) = self.scopes.lock().unwrap().get(owner) {
            return s.clone();
        }
        self.info
            .lock()
            .unwrap()
            .iter()
            .filter(|i| i.owner == owner)
            .map(|i| i.scope.clone())
            .collect()
    }

    fn jadibot_limit(&self) -> usize {
        *self.limit.lock().unwrap()
    }
}

#[derive(Debug, Default)]
pub(crate) struct StubSock {
    pub terkirim: Mutex<Vec<(String, String)>>,
    pub gagal: bool,
}

fn gagal() -> SockError {
    SockError::baru("tidak dipakai")
}

impl Sock for StubSock {
    fn ada_whatsapp(&self, _: &[String]) -> Result<Vec<AdaWhatsapp>, SockError> {
        Err(gagal())
    }
    fn foto_profil(&self, _: &str, _: &str) -> Result<Option<String>, SockError> {
        Err(gagal())
    }
    fn metadata_grup(&self, _: &str) -> Result<Value, SockError> {
        Err(gagal())
    }
    fn semua_grup(&self) -> Result<Value, SockError> {
        Err(gagal())
    }
    fn ubah_peserta(&self, _: &str, _: &[String], _: AksiPeserta) -> Result<(), SockError> {
        Err(gagal())
    }
    fn set_foto_profil(&self, _: &str, _: &[u8]) -> Result<(), SockError> {
        Err(gagal())
    }
    fn keluar_grup(&self, _: &str) -> Result<(), SockError> {
        Err(gagal())
    }
    fn kode_undangan(&self, _: &str) -> Result<String, SockError> {
        Err(gagal())
    }
    fn info_undangan(&self, _: &str) -> Result<Value, SockError> {
        Err(gagal())
    }
    fn buat_grup(&self, _: &str, _: &[String]) -> Result<Value, SockError> {
        Err(gagal())
    }
    fn terima_undangan(&self, _: &str) -> Result<String, SockError> {
        Err(gagal())
    }
    fn tandai_dibaca(&self, _: &[Value]) -> Result<(), SockError> {
        Err(gagal())
    }
    fn presence(&self, _: &str, _: &str) -> Result<(), SockError> {
        Err(gagal())
    }
    fn status_teks(&self, _: &str) -> Result<Value, SockError> {
        Err(gagal())
    }
    fn nama_kontak(&self, _: &str) -> Result<String, SockError> {
        Err(gagal())
    }
    fn profil_bisnis(&self, _: &str) -> Result<Option<Value>, SockError> {
        Err(gagal())
    }
    fn set_bio(&self, _: &str) -> Result<(), SockError> {
        Err(gagal())
    }
    fn set_nama(&self, _: &str) -> Result<(), SockError> {
        Err(gagal())
    }
    fn hapus_foto_bot(&self) -> Result<(), SockError> {
        Err(gagal())
    }
    fn blokir(&self, _: &str, _: bool) -> Result<(), SockError> {
        Err(gagal())
    }
    fn kirim_ke(&self, jid: &str, teks: &str) -> Result<(), SockError> {
        if self.gagal {
            return Err(gagal());
        }
        self.terkirim
            .lock()
            .unwrap()
            .push((jid.to_string(), teks.to_string()));
        Ok(())
    }
}

pub(crate) fn sesi(owner: &str, number: &str, online: bool, uptime_secs: u64) -> InfoJadibot {
    InfoJadibot {
        owner: owner.into(),
        number: number.into(),
        scope: format!("main:jadibot:{owner}:{number}"),
        online,
        uptime_secs,
    }
}
