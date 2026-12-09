//! Implementasi nyata [`Sock`] di atas klien WhatsApp.
//!
//! Trait [`Sock`] sinkron, klien asinkron; jembatannya [`crate::bridge::blokir`]
//! (block_in_place di multi-thread, Handle::block_on di current-thread). Karena
//! current-thread tidak boleh memblokir worker, pemanggil di jalur itu WAJIB
//! sudah di thread blocking — lihat [`crate::bridge`].
//!
//! Bentuk hasil mengikuti Baileys karena plugin JS membaca kunci itu apa adanya.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;

use oktz_plugin_api::{AdaWhatsapp, AksiPeserta, Sock, SockError, TemaGrup};
use serde_json::{Value, json};
use whatsapp_rust::NodeBuilder;
use whatsapp_rust::RevokeType;
use whatsapp_rust::download::MediaType;
use whatsapp_rust::prelude::*;
use whatsapp_rust::upload::UploadOptions;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::{
    ChatActivity, GroupCreateOptions, GroupMetadata, GroupParticipant, GroupParticipantOptions,
    ParticipantType, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType,
};

/// `Sock` produksi: meneruskan panggilan sinkron plugin ke klien WhatsApp.
pub struct SockKlien {
    client: Arc<Client>,
}

impl std::fmt::Debug for SockKlien {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SockKlien")
    }
}

impl SockKlien {
    pub fn baru(client: Arc<Client>) -> Arc<dyn Sock> {
        Arc::new(Self { client })
    }

    /// Tunggu future dari konteks sinkron lewat [`crate::bridge::blokir`].
    fn tunggu<F: Future>(&self, fut: F) -> Result<F::Output, SockError> {
        crate::bridge::blokir(fut).map_err(SockError::baru)
    }

    /// Jalankan future `Result<T, E>`; error WhatsApp jadi pesan `SockError`.
    fn jalan<F, T, E>(&self, fut: F, konteks: &str) -> Result<T, SockError>
    where
        F: Future<Output = Result<T, E>>,
        E: std::fmt::Display,
    {
        match self.tunggu(fut)? {
            Ok(v) => Ok(v),
            Err(e) => Err(SockError::baru(format!("{konteks}: {e}"))),
        }
    }
}

/// JID sudah berbentuk teks; biarkan parser yang memutuskan valid atau tidak.
fn ke_jid(teks: &str, konteks: &str) -> Result<Jid, SockError> {
    teks.trim()
        .parse::<Jid>()
        .map_err(|e| SockError::baru(format!("{konteks}: jid tidak valid {teks:?}: {e}")))
}

/// Nomor polos (`628xx`, `+62 8xx`) jadi JID PN; teks ber-JID dibiarkan.
fn jid_nomor(nomor: &str, konteks: &str) -> Result<Jid, SockError> {
    if nomor.contains('@') {
        return ke_jid(nomor, konteks);
    }
    let digit: String = nomor.chars().filter(char::is_ascii_digit).collect();
    if digit.is_empty() {
        return Err(SockError::baru(format!(
            "{konteks}: nomor tidak punya digit: {nomor:?}"
        )));
    }
    format!("{digit}@s.whatsapp.net")
        .parse::<Jid>()
        .map_err(|e| SockError::baru(format!("{konteks}: jid tidak valid {nomor:?}: {e}")))
}

/// `admin` Baileys: `"superadmin"`, `"admin"`, atau `null`.
fn admin_kata(tipe: ParticipantType) -> Value {
    match tipe {
        ParticipantType::SuperAdmin => json!("superadmin"),
        ParticipantType::Admin => json!("admin"),
        ParticipantType::Member => Value::Null,
    }
}

fn jid_teks(j: &Option<Jid>) -> Value {
    match j {
        Some(j) => json!(j.to_string()),
        None => Value::Null,
    }
}

fn peserta_json(p: &GroupParticipant) -> Value {
    json!({
        "id": p.jid.to_string(),
        "admin": admin_kata(p.participant_type),
        "lid": jid_teks(&p.lid),
        "phoneNumber": jid_teks(&p.phone_number),
    })
}

/// Metadata grup dalam bentuk Baileys. Waktu dikali 1000 karena Baileys
/// memakai milidetik, klien mengembalikan detik.
pub fn metadata_json(m: &GroupMetadata) -> Value {
    let peserta: Vec<Value> = m.participants.iter().map(peserta_json).collect();
    json!({
        "id": m.id.to_string(),
        "subject": m.subject,
        "subjectOwner": jid_teks(&m.subject_owner),
        "subjectTime": m.subject_time.map(|s| s.saturating_mul(1000)),
        "creation": m.creation_time.map(|s| s.saturating_mul(1000)),
        "owner": jid_teks(&m.creator),
        "desc": m.description,
        "descId": m.description_id,
        "descOwner": jid_teks(&m.description_owner),
        "descTime": m.description_time.map(|s| s.saturating_mul(1000)),
        "restrict": m.is_locked,
        "announce": m.is_announcement,
        "size": m.participant_count.unwrap_or(peserta.len() as u32),
        "isCommunity": m.is_parent_group,
        "isCommunityAnnounce": m.is_default_sub_group,
        "linkedParent": jid_teks(&m.parent_group_jid),
        "participants": peserta,
    })
}

/// Kelompokkan entri `readMessages` per (chat, pengirim): satu balasan hanya
/// bisa menyebut satu chat + satu pengirim.
pub fn kelompokkan_dibaca(pesan: &[Value]) -> Vec<(String, Option<String>, Vec<String>)> {
    let mut peta: BTreeMap<(String, Option<String>), Vec<String>> = BTreeMap::new();
    for entri in pesan {
        let Some(chat) = entri.get("remoteJid").and_then(Value::as_str) else {
            continue;
        };
        let Some(id) = entri.get("id").and_then(Value::as_str) else {
            continue;
        };
        let pengirim = entri
            .get("participant")
            .and_then(Value::as_str)
            .map(str::to_string);
        peta.entry((chat.to_string(), pengirim))
            .or_default()
            .push(id.to_string());
    }
    peta.into_iter()
        .map(|((chat, pengirim), id)| (chat, pengirim, id))
        .collect()
}

impl Sock for SockKlien {
    fn ada_whatsapp(&self, nomor: &[String]) -> Result<Vec<AdaWhatsapp>, SockError> {
        let jids: Vec<Jid> = nomor
            .iter()
            .map(|n| jid_nomor(n, "onWhatsApp"))
            .collect::<Result<_, _>>()?;
        let hasil = self.jalan(self.client.contacts().is_on_whatsapp(&jids), "onWhatsApp")?;

        // Balasan server tidak dijamin urut seperti permintaan.
        let mut peta: BTreeMap<String, bool> = BTreeMap::new();
        for r in &hasil {
            peta.insert(r.jid.user.as_str().to_string(), r.is_registered);
            if let Some(pn) = &r.pn_jid {
                peta.insert(pn.user.as_str().to_string(), r.is_registered);
            }
            if let Some(lid) = &r.lid {
                peta.insert(lid.user.as_str().to_string(), r.is_registered);
            }
        }
        Ok(jids
            .iter()
            .map(|j| AdaWhatsapp {
                jid: j.to_string(),
                ada: peta.get(j.user.as_str()).copied().unwrap_or(false),
            })
            .collect())
    }

    fn foto_profil(&self, jid: &str, tipe: &str) -> Result<Option<String>, SockError> {
        let j = ke_jid(jid, "profilePictureUrl")?;
        // Baileys: "image" (penuh) atau "preview"; selain itu dianggap preview.
        let tipe_gambar = if tipe == "image" {
            ProfilePictureType::Full
        } else {
            ProfilePictureType::Preview
        };
        let pic = self.jalan(
            self.client.pictures().lookup(ProfilePictureRequest::new(
                ProfilePictureTarget::Contact(&j),
                tipe_gambar,
            )),
            "profilePictureUrl",
        )?;
        Ok(pic.into_found().map(|p| p.url))
    }

    fn metadata_grup(&self, jid: &str) -> Result<Value, SockError> {
        let j = ke_jid(jid, "groupMetadata")?;
        let meta = self.jalan(self.client.groups().fetch_metadata(&j), "groupMetadata")?;
        Ok(metadata_json(&meta))
    }

    fn semua_grup(&self) -> Result<Value, SockError> {
        // 0.8 menghapus `get_participating` (HashMap berisi metadata penuh);
        // `list_participating` hanya memberi overview tanpa participants.
        // Bentuk JSON Baileys dipertahankan: metadata penuh di-fetch per grup.
        let daftar = self.jalan(
            self.client.groups().list_participating(),
            "groupFetchAllParticipating",
        )?;
        let jids: Vec<Jid> = daftar.iter().map(|g| g.id.clone()).collect();
        // 0.8 tidak menyediakan jalur batch metadata; fetch per grup cukup
        // untuk ukuran roster bot ini.
        let mut out = serde_json::Map::new();
        for j in jids {
            match self.jalan(
                self.client.groups().fetch_metadata(&j),
                "groupFetchAllParticipating",
            ) {
                Ok(meta) => {
                    out.insert(j.to_string(), metadata_json(&meta));
                }
                Err(e) => {
                    tracing::warn!(error = %e, grup = %j, "gagal fetch metadata grup");
                }
            }
        }
        Ok(Value::Object(out))
    }

    fn ubah_peserta(
        &self,
        jid: &str,
        peserta: &[String],
        aksi: AksiPeserta,
    ) -> Result<(), SockError> {
        let j = ke_jid(jid, "groupParticipantsUpdate")?;
        let anggota: Vec<Jid> = peserta
            .iter()
            .map(|p| jid_nomor(p, "groupParticipantsUpdate"))
            .collect::<Result<_, _>>()?;
        let groups = self.client.groups();
        match aksi {
            AksiPeserta::Tambah => self.jalan(
                groups.add_participants(&j, &anggota),
                "groupParticipantsUpdate",
            )?,
            AksiPeserta::Keluar => self.jalan(
                groups.remove_participants(&j, &anggota),
                "groupParticipantsUpdate",
            )?,
            AksiPeserta::Naikkan => self.jalan(
                groups.promote_participants(&j, &anggota),
                "groupParticipantsUpdate",
            )?,
            AksiPeserta::Turunkan => self.jalan(
                groups.demote_participants(&j, &anggota),
                "groupParticipantsUpdate",
            )?,
        };
        Ok(())
    }

    fn set_foto_profil(&self, jid: &str, isi: &[u8]) -> Result<(), SockError> {
        let j = ke_jid(jid, "updateProfilePicture")?;
        if j.is_group() {
            self.jalan(
                self.client.groups().set_profile_picture(&j, isi.to_vec()),
                "updateProfilePicture",
            )?;
        } else {
            // Klien hanya bisa mengubah foto profil sendiri.
            self.jalan(
                self.client.profile().set_profile_picture(isi.to_vec()),
                "updateProfilePicture",
            )?;
        }
        Ok(())
    }

    fn keluar_grup(&self, jid: &str) -> Result<(), SockError> {
        let j = ke_jid(jid, "groupLeave")?;
        self.jalan(self.client.groups().leave(j), "groupLeave")
    }

    fn kode_undangan(&self, jid: &str) -> Result<String, SockError> {
        let j = ke_jid(jid, "groupInviteCode")?;
        self.jalan(
            self.client.groups().get_invite_link(j, false),
            "groupInviteCode",
        )
    }

    fn info_undangan(&self, kode: &str) -> Result<Value, SockError> {
        let meta = self.jalan(
            self.client.groups().get_invite_info(kode),
            "groupGetInviteInfo",
        )?;
        Ok(metadata_json(&meta))
    }

    fn buat_grup(&self, subjek: &str, peserta: &[String]) -> Result<Value, SockError> {
        let mut opsi = GroupCreateOptions::new(subjek);
        for p in peserta {
            opsi =
                opsi.with_participant(GroupParticipantOptions::new(jid_nomor(p, "groupCreate")?));
        }
        let hasil = self.jalan(self.client.groups().create_group(opsi), "groupCreate")?;
        Ok(metadata_json(&hasil.metadata))
    }

    fn terima_undangan(&self, kode: &str) -> Result<String, SockError> {
        let hasil = self.jalan(
            self.client.groups().join_with_invite_code(kode),
            "groupAcceptInvite",
        )?;
        Ok(hasil.group_jid().to_string())
    }

    fn tandai_dibaca(&self, pesan: &[Value]) -> Result<(), SockError> {
        for (chat, pengirim, ids) in kelompokkan_dibaca(pesan) {
            let c = ke_jid(&chat, "readMessages")?;
            let p = pengirim
                .as_deref()
                .map(|s| ke_jid(s, "readMessages"))
                .transpose()?;
            let teks: Vec<&str> = ids.iter().map(String::as_str).collect();
            self.jalan(
                self.client.mark_as_read(&c, p.as_ref(), &teks),
                "readMessages",
            )?;
        }
        Ok(())
    }

    fn presence(&self, jenis: &str, jid: &str) -> Result<(), SockError> {
        let j = ke_jid(jid, "sendPresenceUpdate")?;
        match jenis {
            "available" => self.jalan(self.client.presence().set_available(), "sendPresenceUpdate"),
            "unavailable" => self.jalan(
                self.client.presence().set_unavailable(),
                "sendPresenceUpdate",
            ),
            "composing" => self.jalan(
                self.client.chatstate().send_composing(&j),
                "sendPresenceUpdate",
            ),
            "recording" => self.jalan(
                self.client.chatstate().send_recording(&j),
                "sendPresenceUpdate",
            ),
            "paused" => self.jalan(
                self.client.chatstate().send(&j, ChatActivity::Idle),
                "sendPresenceUpdate",
            ),
            lain => Err(SockError::baru(format!(
                "sendPresenceUpdate: jenis tidak dikenal: {lain:?}"
            ))),
        }
    }

    fn status_teks(&self, jid: &str) -> Result<Value, SockError> {
        let j = ke_jid(jid, "fetchStatus")?;
        let peta = self.jalan(
            self.client
                .contacts()
                .get_user_info(std::slice::from_ref(&j)),
            "fetchStatus",
        )?;
        // `setAt` tidak dikirim server lewat usync; tetap ada sebagai null.
        let status = peta
            .values()
            .next()
            .and_then(|u| u.status.clone())
            .map(Value::String)
            .unwrap_or(Value::Null);
        Ok(json!({"status": status, "setAt": Value::Null}))
    }

    fn nama_kontak(&self, _jid: &str) -> Result<String, SockError> {
        // `sock.getName` di Baileys membaca toko kontak lokal. Klien Rust tidak
        // menyimpannya, jadi lebih jujur error daripada mengarang nama.
        Err(SockError::baru(
            "getName: klien Rust tidak menyimpan toko kontak",
        ))
    }

    fn profil_bisnis(&self, jid: &str) -> Result<Option<Value>, SockError> {
        let j = ke_jid(jid, "getBusinessProfile")?;
        let profil = self.jalan(self.client.get_business_profile(&j), "getBusinessProfile")?;
        match profil {
            Some(p) => serde_json::to_value(&p)
                .map(Some)
                .map_err(|e| SockError::baru(format!("getBusinessProfile: serialize: {e}"))),
            None => Ok(None),
        }
    }

    /// `sock.updateProfileStatus(status)` — bio bot sendiri (`features/profile.rs:55`).
    fn set_bio(&self, status: &str) -> Result<(), SockError> {
        self.jalan(
            self.client.profile().set_status_text(status),
            "updateProfileStatus",
        )
    }

    /// `sock.updateProfileName(nama)` — push name bot (`features/profile.rs:77`).
    fn set_nama(&self, nama: &str) -> Result<(), SockError> {
        self.jalan(
            async { self.client.profile().set_push_name(nama).await.map(|_| ()) },
            "updateProfileName",
        )
    }

    /// `sock.removeProfilePicture()` — foto profil bot sendiri
    /// (`features/profile.rs:137`).
    fn hapus_foto_bot(&self) -> Result<(), SockError> {
        // `SetProfilePictureResponse` tidak diekspor publik; nilai identitas
        // diambil tanpa menyebut tipenya.
        let resp = self.jalan(
            self.client.profile().remove_profile_picture(),
            "removeProfilePicture",
        )?;
        let _ = resp.id;
        Ok(())
    }

    /// `sock.updateBlockStatus(jid, "block" | "unblock")`
    /// (`features/blocking.rs:60/72`).
    fn blokir(&self, jid: &str, blokir: bool) -> Result<(), SockError> {
        let j = ke_jid(jid, "updateBlockStatus")?;
        if blokir {
            self.jalan(self.client.blocking().block(&j), "block")
        } else {
            self.jalan(self.client.blocking().unblock(&j), "unblock")
        }
    }

    fn hapus_pesan(
        &self,
        chat: &str,
        message_id: &str,
        participant: &str,
        from_me: bool,
    ) -> Result<(), SockError> {
        // `sendMessage(chat, { delete: key })` (`delete.js:49`): pesan bot
        // sendiri = `RevokeType::Sender`, pesan orang lain = `Admin`.
        let to = ke_jid(chat, "sendMessage{delete}")?;
        let tipe = if from_me {
            RevokeType::Sender
        } else {
            RevokeType::Admin {
                original_sender: ke_jid(participant, "sendMessage{delete}")?,
            }
        };
        self.jalan(
            async {
                self.client
                    .revoke_message_raw(to, message_id, tipe)
                    .await
                    .map(|_| ())
            },
            "sendMessage{delete}",
        )
    }

    fn kirim_ke(&self, jid: &str, teks: &str) -> Result<(), SockError> {
        let j = ke_jid(jid, "sendMessage")?;
        self.jalan(
            async {
                self.client
                    .send(SendRequest::new(&j, wa::Message::text(teks)))
                    .await
                    .map(|_| ())
            },
            "sendMessage",
        )
    }

    fn set_tema_grup(&self, jid: &str, tema: &TemaGrup) -> Result<(), SockError> {
        let j = ke_jid(jid, "setTemaGrup")?;
        if !j.is_group() {
            return Err(SockError::baru("setTemaGrup hanya untuk grup (@g.us)"));
        }
        let tema = tema.clone();
        self.jalan(
            async move {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);

                let chat_theme_bytes = match tema {
                    TemaGrup::Reset => encode_chat_theme_reset(now_ms),
                    TemaGrup::WarnaSolid { argb, doodle } => {
                        encode_chat_theme_solid(now_ms, argb, doodle)
                    }
                    TemaGrup::Wallpaper(img_bytes) => {
                        let up = self
                            .client
                            .upload(img_bytes, MediaType::ChatWallpaper, UploadOptions::default())
                            .await
                            .map_err(|e| format!("upload wallpaper: {e}"))?;
                        encode_chat_theme_wallpaper(
                            now_ms,
                            &up.direct_path,
                            &up.media_key,
                            &up.file_enc_sha256,
                            &up.file_sha256,
                            0.0,
                        )
                    }
                };

                let raw_msg = encode_protocol_chat_theme(&chat_theme_bytes);
                let padded = pad_random_max16(&raw_msg);

                let (_skdm, ciphertext) = self
                    .client
                    .signal()
                    .encrypt_group_message(&j, &padded)
                    .await
                    .map_err(|e| format!("encrypt group: {e}"))?;

                let msg_id = self.client.generate_message_id();
                let enc = NodeBuilder::new("enc")
                    .attr("v", "2")
                    .attr("type", "skmsg")
                    .attr("mediatype", "chat_theme")
                    .bytes(ciphertext)
                    .build();
                let node = NodeBuilder::new("message")
                    .attr("id", msg_id.as_str())
                    .attr("to", j.to_string())
                    .attr("type", "media")
                    .children([enc])
                    .build();

                self.client
                    .send_node(node)
                    .await
                    .map_err(|e| format!("send_node: {e}"))?;
                Ok::<(), String>(())
            },
            "setTemaGrup",
        )
    }
}

fn pb_write_varint(buf: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        buf.push(((v as u8) & 0x7f) | 0x80);
        v >>= 7;
    }
    buf.push(v as u8);
}

fn pb_write_bytes(buf: &mut Vec<u8>, tag: u64, data: &[u8]) {
    pb_write_varint(buf, tag);
    pb_write_varint(buf, data.len() as u64);
    buf.extend_from_slice(data);
}

fn encode_chat_theme_reset(ts_ms: u64) -> Vec<u8> {
    let mut w = Vec::with_capacity(16);
    pb_write_varint(&mut w, 8);
    pb_write_varint(&mut w, ts_ms);
    pb_write_varint(&mut w, 16);
    pb_write_varint(&mut w, 1);
    w
}

fn encode_chat_theme_solid(ts_ms: u64, argb: u32, doodle: bool) -> Vec<u8> {
    let mut sub = Vec::with_capacity(14);
    pb_write_varint(&mut sub, 13);
    sub.extend_from_slice(&argb.to_le_bytes());
    pb_write_varint(&mut sub, 21);
    sub.extend_from_slice(&argb.to_le_bytes());
    pb_write_varint(&mut sub, 24);
    pb_write_varint(&mut sub, u64::from(doodle));

    let mut w = Vec::with_capacity(32);
    pb_write_varint(&mut w, 8);
    pb_write_varint(&mut w, ts_ms);
    pb_write_bytes(&mut w, 90, &sub);
    w
}

fn encode_chat_theme_wallpaper(
    ts_ms: u64,
    direct_path: &str,
    media_key: &[u8],
    file_enc_sha256: &[u8],
    file_sha256: &[u8],
    dim_level: f32,
) -> Vec<u8> {
    let mut sub = Vec::with_capacity(direct_path.len() + 128);
    pb_write_bytes(&mut sub, 10, direct_path.as_bytes());
    pb_write_bytes(&mut sub, 18, media_key);
    pb_write_bytes(&mut sub, 26, file_enc_sha256);
    pb_write_bytes(&mut sub, 34, file_sha256);
    pb_write_varint(&mut sub, 45);
    sub.extend_from_slice(&dim_level.to_le_bytes());

    let mut w = Vec::with_capacity(sub.len() + 24);
    pb_write_varint(&mut w, 8);
    pb_write_varint(&mut w, ts_ms);
    pb_write_bytes(&mut w, 106, &sub);
    w
}

fn encode_protocol_chat_theme(chat_theme: &[u8]) -> Vec<u8> {
    let mut proto = Vec::with_capacity(chat_theme.len() + 12);
    pb_write_varint(&mut proto, 16);
    pb_write_varint(&mut proto, 34);
    pb_write_bytes(&mut proto, 242, chat_theme);

    let mut msg = Vec::with_capacity(proto.len() + 6);
    pb_write_bytes(&mut msg, 98, &proto);
    msg
}

fn pad_random_max16(data: &[u8]) -> Vec<u8> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1);
    let pad_len = ((nanos % 16) as u8) + 1;
    let mut out = Vec::with_capacity(data.len() + pad_len as usize);
    out.extend_from_slice(data);
    out.resize(data.len() + pad_len as usize, pad_len);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_kata_mengikuti_baileys() {
        assert_eq!(admin_kata(ParticipantType::SuperAdmin), json!("superadmin"));
        assert_eq!(admin_kata(ParticipantType::Admin), json!("admin"));
        assert_eq!(admin_kata(ParticipantType::Member), Value::Null);
    }

    #[test]
    fn jid_nomor_menerima_format_bebas_dan_jid() {
        assert_eq!(
            jid_nomor("+62 812-345", "t").unwrap().to_string(),
            "62812345@s.whatsapp.net"
        );
        assert_eq!(
            jid_nomor("62812345@s.whatsapp.net", "t")
                .unwrap()
                .to_string(),
            "62812345@s.whatsapp.net"
        );
        assert!(jid_nomor("bukan nomor", "t").is_err());
    }

    #[test]
    fn kelompokkan_dibaca_menyatukan_id_per_chat_dan_pengirim() {
        let pesan = vec![
            json!({"remoteJid": "6281@g.us", "id": "A", "participant": "6282@s.whatsapp.net"}),
            json!({"remoteJid": "6281@g.us", "id": "B", "participant": "6282@s.whatsapp.net"}),
            json!({"remoteJid": "6281@g.us", "id": "C", "participant": "6283@s.whatsapp.net"}),
            json!({"remoteJid": "6282@s.whatsapp.net", "id": "D"}),
            json!({"remoteJid": "6282@s.whatsapp.net"}),
        ];
        let hasil = kelompokkan_dibaca(&pesan);
        assert_eq!(hasil.len(), 3);
        assert!(hasil.contains(&(
            "6281@g.us".to_string(),
            Some("6282@s.whatsapp.net".to_string()),
            vec!["A".to_string(), "B".to_string()]
        )));
        assert!(hasil.contains(&(
            "6281@g.us".to_string(),
            Some("6283@s.whatsapp.net".to_string()),
            vec!["C".to_string()]
        )));
        assert!(hasil.contains(&(
            "6282@s.whatsapp.net".to_string(),
            None,
            vec!["D".to_string()]
        )));
    }
}
