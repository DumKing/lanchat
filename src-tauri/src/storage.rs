use crate::file_server::FileMeta;
use crate::identity::{normalize_device_id, resolve_device_id, resolve_profile_device_id};
use crate::network::local_ip_address;
use crate::protocol::{AdminNotificationDecisionFrame, AdminNotificationFrame, SimulationMeta};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

pub const DEFAULT_GROUP_ID: &str = "lan-room";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub device_id: String,
    pub nickname: String,
    pub listen_port: u16,
    pub avatar: Option<String>,
    pub nickname_locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub device_id: String,
    pub nickname: String,
    pub note: Option<String>,
    pub avatar: Option<String>,
    pub address: String,
    pub port: u16,
    pub online: bool,
    pub last_seen_at: i64,
    pub client_kind: String,
    pub supports_chat: bool,
    pub nickname_locked: bool,
    pub build_version: String,
    pub build_timestamp: i64,
    pub platform_os: String,
}

impl Peer {
    pub fn supports_full_features(&self) -> bool {
        self.supports_chat
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub kind: ConversationKind,
    pub peer_device_id: Option<String>,
    pub updated_at: i64,
    pub unread_count: u32,
    pub is_private: bool,
    pub owner_device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatsRecord {
    pub id: String,
    pub game: String,
    pub device_id: String,
    pub nickname: String,
    pub total_games: u32,
    pub wins: u32,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinesweeperLeaderboardRecord {
    pub id: String,
    pub device_id: String,
    pub nickname: String,
    pub difficulty_key: String,
    pub difficulty_label: String,
    pub width: u32,
    pub height: u32,
    pub mines: u32,
    pub elapsed_ms: i64,
    pub moves: u32,
    pub finished_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Direct,
    Group,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelMemberSeed {
    pub device_id: String,
    pub nickname: String,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelMember {
    pub channel_id: String,
    pub device_id: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub online: bool,
    pub last_seen_at: i64,
    pub is_owner: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateChannelRecord {
    pub id: String,
    pub title: String,
    pub owner_device_id: String,
    pub owner_nickname: String,
    pub channel_key: String,
    pub key_version: u32,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub sender_device_id: String,
    pub content: String,
    pub message_type: MessageType,
    pub file_meta: Option<FileMeta>,
    pub status: MessageStatus,
    pub simulation: Option<SimulationMeta>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationAudit {
    pub id: String,
    pub operator_device_id: String,
    pub operator_nickname: String,
    pub simulated_device_id: String,
    pub action_kind: String,
    pub target_id: Option<String>,
    pub display_label: bool,
    pub content: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminNotificationRecord {
    pub notification_id: String,
    pub target_device_id: String,
    pub title: String,
    pub content: String,
    pub template: String,
    pub support_url: Option<String>,
    pub display_mode: String,
    pub deadline_at: Option<i64>,
    pub timeout_policy: String,
    pub force_open_main_window: bool,
    pub issued_by_device_id: String,
    pub issued_by_nickname: String,
    pub created_at: i64,
    pub status: String,
    pub submitted_at: Option<i64>,
    pub decided_at: Option<i64>,
    pub decision_by_device_id: Option<String>,
    pub decision_by_nickname: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageType {
    Text,
    File,
    Voice,
    System,
}

impl MessageType {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            MessageType::Text => "text",
            MessageType::File => "file",
            MessageType::Voice => "voice",
            MessageType::System => "system",
        }
    }

    pub(crate) fn from_str(value: &str) -> Self {
        match value {
            "file" => MessageType::File,
            "voice" => MessageType::Voice,
            "system" => MessageType::System,
            _ => MessageType::Text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Sending,
    Sent,
    Delivered,
    Failed,
}

impl MessageStatus {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            MessageStatus::Sending => "sending",
            MessageStatus::Sent => "sent",
            MessageStatus::Delivered => "delivered",
            MessageStatus::Failed => "failed",
        }
    }

    pub(crate) fn from_str(value: &str) -> Self {
        match value {
            "sending" => MessageStatus::Sending,
            "delivered" => MessageStatus::Delivered,
            "failed" => MessageStatus::Failed,
            _ => MessageStatus::Sent,
        }
    }
}

pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("创建数据目录失败：{err}"))?;
        }
        let conn = Connection::open(path).map_err(|err| format!("打开本地数据库失败：{err}"))?;
        // 显式切回 DELETE 日志模式，确保曾被测试版改成 WAL 的数据库重新打开后自动恢复为单文件 DELETE 模式
        conn.execute_batch("PRAGMA journal_mode = DELETE;")
            .map_err(|err| format!("配置本地数据库日志模式失败：{err}"))?;
        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.init()?;
        Ok(storage)
    }

    fn init(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS profile (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                device_id TEXT NOT NULL,
                nickname TEXT NOT NULL,
                listen_port INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS peers (
                device_id TEXT PRIMARY KEY,
                nickname TEXT NOT NULL,
                address TEXT NOT NULL,
                port INTEGER NOT NULL,
                online INTEGER NOT NULL,
                last_seen_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS device_notes (
                device_id TEXT PRIMARY KEY,
                note TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS conversations (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                kind TEXT NOT NULL,
                peer_device_id TEXT,
                updated_at INTEGER NOT NULL,
                unread_count INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                sender_device_id TEXT NOT NULL,
                content TEXT NOT NULL,
                status TEXT NOT NULL,
                simulation_operator_device_id TEXT,
                simulation_operator_nickname TEXT,
                simulation_display_label INTEGER,
                simulation_created_at INTEGER,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS game_stats (
                id TEXT PRIMARY KEY,
                game TEXT NOT NULL,
                device_id TEXT NOT NULL,
                nickname TEXT NOT NULL,
                total_games INTEGER NOT NULL,
                wins INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS minesweeper_leaderboard (
                id TEXT PRIMARY KEY,
                device_id TEXT NOT NULL,
                nickname TEXT NOT NULL,
                difficulty_key TEXT NOT NULL,
                difficulty_label TEXT NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                mines INTEGER NOT NULL,
                elapsed_ms INTEGER NOT NULL,
                moves INTEGER NOT NULL,
                finished_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS simulation_audits (
                id TEXT PRIMARY KEY,
                operator_device_id TEXT NOT NULL,
                operator_nickname TEXT NOT NULL,
                simulated_device_id TEXT NOT NULL,
                action_kind TEXT NOT NULL,
                target_id TEXT,
                display_label INTEGER NOT NULL,
                content TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS admin_notifications (
                notification_id TEXT PRIMARY KEY,
                target_device_id TEXT NOT NULL,
                title TEXT NOT NULL,
                content TEXT NOT NULL,
                template TEXT NOT NULL DEFAULT '',
                support_url TEXT,
                display_mode TEXT NOT NULL,
                deadline_at INTEGER,
                timeout_policy TEXT NOT NULL DEFAULT 'manual_review',
                force_open_main_window INTEGER NOT NULL DEFAULT 0,
                issued_by_device_id TEXT NOT NULL,
                issued_by_nickname TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                status TEXT NOT NULL DEFAULT 'pending',
                submitted_at INTEGER,
                decided_at INTEGER,
                decision_by_device_id TEXT,
                decision_by_nickname TEXT
            );
            CREATE TABLE IF NOT EXISTS private_channels (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                owner_device_id TEXT NOT NULL,
                owner_nickname TEXT NOT NULL,
                channel_key TEXT NOT NULL,
                key_version INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS channel_members (
                channel_id TEXT NOT NULL,
                device_id TEXT NOT NULL,
                nickname TEXT NOT NULL,
                avatar TEXT,
                invited_at INTEGER NOT NULL,
                PRIMARY KEY(channel_id, device_id)
            );
            CREATE TABLE IF NOT EXISTS channel_mutes (
                channel_id TEXT NOT NULL,
                device_id TEXT NOT NULL,
                muted INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY(channel_id, device_id)
            );
            CREATE INDEX IF NOT EXISTS idx_messages_conversation_created
                ON messages(conversation_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_game_stats_game
                ON game_stats(game, wins DESC, total_games DESC);
            CREATE INDEX IF NOT EXISTS idx_minesweeper_leaderboard_difficulty
                ON minesweeper_leaderboard(difficulty_key, elapsed_ms ASC);
            ",
        )
        .map_err(|err| format!("初始化本地数据库失败：{err}"))?;
        ensure_column(
            &conn,
            "messages",
            "message_type",
            "TEXT NOT NULL DEFAULT 'text'",
        )?;
        conn.execute(
            "DELETE FROM messages
             WHERE conversation_id = ?1
               AND message_type = 'system'
               AND (content LIKE '% 上线了' OR content LIKE '% 下线了')",
            params![DEFAULT_GROUP_ID],
        )
        .map_err(|err| format!("清理历史上下线通知失败：{err}"))?;
        ensure_column(&conn, "messages", "file_name", "TEXT")?;
        ensure_column(&conn, "messages", "file_size", "INTEGER")?;
        ensure_column(&conn, "messages", "file_url", "TEXT")?;
        ensure_column(&conn, "messages", "file_mime_type", "TEXT")?;
        ensure_column(&conn, "messages", "file_duration_ms", "INTEGER")?;
        ensure_column(&conn, "messages", "simulation_operator_device_id", "TEXT")?;
        ensure_column(&conn, "messages", "simulation_operator_nickname", "TEXT")?;
        ensure_column(&conn, "messages", "simulation_display_label", "INTEGER")?;
        ensure_column(&conn, "messages", "simulation_created_at", "INTEGER")?;
        ensure_column(&conn, "profile", "avatar", "TEXT")?;
        ensure_column(
            &conn,
            "profile",
            "nickname_locked",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(&conn, "peers", "avatar", "TEXT")?;
        ensure_column(
            &conn,
            "peers",
            "client_kind",
            "TEXT NOT NULL DEFAULT 'full'",
        )?;
        ensure_column(
            &conn,
            "peers",
            "supports_chat",
            "INTEGER NOT NULL DEFAULT 1",
        )?;
        ensure_column(
            &conn,
            "peers",
            "nickname_locked",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(&conn, "peers", "build_version", "TEXT NOT NULL DEFAULT ''")?;
        ensure_column(
            &conn,
            "peers",
            "build_timestamp",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(&conn, "peers", "platform_os", "TEXT NOT NULL DEFAULT ''")?;
        ensure_column(
            &conn,
            "channel_members",
            "muted",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(
            &conn,
            "admin_notifications",
            "force_open_main_window",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        Ok(())
    }

    pub fn get_or_create_profile(&self) -> Result<Profile, String> {
        if let Some(mut profile) = self.get_profile()? {
            let resolved_id = resolve_device_id();
            let desired_id = resolve_profile_device_id(&profile.device_id, &resolved_id);
            if desired_id != profile.device_id {
                self.migrate_profile_device_identity(&profile.device_id, &desired_id)?;
                profile.device_id = desired_id;
            }
            self.repair_legacy_private_channel_memberships(&profile, &local_ip_address())?;
            return Ok(profile);
        }

        let profile = Profile {
            device_id: resolve_device_id(),
            nickname: default_nickname(),
            listen_port: 18145,
            avatar: None,
            nickname_locked: false,
        };
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "INSERT INTO profile (id, device_id, nickname, listen_port, avatar, nickname_locked) VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![profile.device_id, profile.nickname, profile.listen_port, profile.avatar, if profile.nickname_locked { 1 } else { 0 }],
        )
        .map_err(|err| format!("保存本机身份失败：{err}"))?;
        drop(conn);
        self.ensure_default_group(0)?;
        self.repair_legacy_private_channel_memberships(&profile, &local_ip_address())?;
        Ok(profile)
    }

    fn repair_legacy_private_channel_memberships(
        &self,
        profile: &Profile,
        local_address: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT cm.channel_id, cm.device_id, p.address
                 FROM channel_members cm
                 LEFT JOIN peers p ON replace(replace(lower(p.device_id), ':', ''), '-', '') = replace(replace(lower(cm.device_id), ':', ''), '-', '')
                 WHERE replace(replace(lower(cm.device_id), ':', ''), '-', '') <> replace(replace(lower(?1), ':', ''), '-', '')
                   AND NOT EXISTS (
                     SELECT 1 FROM channel_members current
                     WHERE current.channel_id = cm.channel_id
                       AND replace(replace(lower(current.device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')
                   )",
            )
            .map_err(|err| format!("读取历史频道成员失败：{err}"))?;
        let candidates = stmt
            .query_map(params![profile.device_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(|err| format!("读取历史频道成员失败：{err}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析历史频道成员失败：{err}"))?;
        drop(stmt);
        drop(conn);

        let mut mac_matches: HashMap<String, Vec<String>> = HashMap::new();
        let mut ip_matches: HashMap<String, Vec<String>> = HashMap::new();
        for (channel_id, device_id, address) in candidates {
            if normalize_device_id(&device_id) == normalize_device_id(&profile.device_id) {
                mac_matches.entry(channel_id).or_default().push(device_id);
            } else if !local_address.trim().is_empty()
                && local_address != "127.0.0.1"
                && address.as_deref() == Some(local_address)
            {
                ip_matches.entry(channel_id).or_default().push(device_id);
            }
        }
        let mut legacy_ids = HashSet::new();
        for (channel_id, ids) in mac_matches {
            if ids.len() == 1 {
                legacy_ids.insert(ids[0].clone());
                ip_matches.remove(&channel_id);
            }
        }
        for ids in ip_matches.values().filter(|ids| ids.len() == 1) {
            legacy_ids.insert(ids[0].clone());
        }
        for legacy_id in legacy_ids {
            self.migrate_profile_device_identity(&legacy_id, &profile.device_id)?;
        }
        Ok(())
    }

    pub fn migrate_profile_device_identity(
        &self,
        old_device_id: &str,
        new_device_id: &str,
    ) -> Result<(), String> {
        let old_device_id = old_device_id.trim().to_ascii_lowercase();
        let new_device_id = normalize_device_id(new_device_id);
        if old_device_id.is_empty() || new_device_id.is_empty() || old_device_id == new_device_id {
            return Ok(());
        }
        let mut conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|err| format!("创建身份迁移事务失败：{err}"))?;
        tx.execute(
            "DELETE FROM channel_members
             WHERE replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')
               AND EXISTS (
                 SELECT 1 FROM channel_members current
                 WHERE current.channel_id = channel_members.channel_id
                   AND replace(replace(lower(current.device_id), ':', ''), '-', '') = replace(replace(lower(?2), ':', ''), '-', '')
               )",
            params![&old_device_id, &new_device_id],
        )
        .map_err(|err| format!("合并频道成员身份失败：{err}"))?;
        tx.execute(
            "DELETE FROM channel_mutes
             WHERE replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')
               AND EXISTS (
                 SELECT 1 FROM channel_mutes current
                 WHERE current.channel_id = channel_mutes.channel_id
                   AND replace(replace(lower(current.device_id), ':', ''), '-', '') = replace(replace(lower(?2), ':', ''), '-', '')
               )",
            params![&old_device_id, &new_device_id],
        )
        .map_err(|err| format!("合并频道禁言身份失败：{err}"))?;
        for statement in [
            "UPDATE channel_members SET device_id = ?2 WHERE replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')",
            "UPDATE private_channels SET owner_device_id = ?2 WHERE replace(replace(lower(owner_device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')",
            "UPDATE channel_mutes SET device_id = ?2 WHERE replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')",
            "UPDATE messages SET sender_device_id = ?2 WHERE replace(replace(lower(sender_device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')",
            "UPDATE conversations SET peer_device_id = ?2 WHERE replace(replace(lower(peer_device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')",
            "UPDATE profile SET device_id = ?2 WHERE id = 1 AND replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?1), ':', ''), '-', '')",
        ] {
            tx.execute(statement, params![&old_device_id, &new_device_id])
                .map_err(|err| format!("迁移本机设备标识失败：{err}"))?;
        }
        tx.commit()
            .map_err(|err| format!("提交本机设备标识迁移失败：{err}"))?;
        Ok(())
    }

    pub fn get_profile(&self) -> Result<Option<Profile>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.query_row(
            "SELECT device_id, nickname, listen_port, avatar, nickname_locked FROM profile WHERE id = 1",
            [],
            |row| {
                Ok(Profile {
                    device_id: row.get(0)?,
                    nickname: row.get(1)?,
                    listen_port: row.get::<_, i64>(2)? as u16,
                    avatar: row.get(3)?,
                    nickname_locked: row.get::<_, i64>(4)? == 1,
                })
            },
        )
        .optional()
        .map_err(|err| format!("读取本机身份失败：{err}"))
    }

    pub fn update_profile(
        &self,
        nickname: &str,
        listen_port: u16,
        avatar: Option<String>,
    ) -> Result<Profile, String> {
        let mut profile = self.get_or_create_profile()?;
        let next_nickname = nickname.trim().to_string();
        if profile.nickname_locked && next_nickname != profile.nickname {
            return Err("管理员已禁止本机修改昵称".to_string());
        }
        profile.nickname = next_nickname;
        profile.listen_port = listen_port;
        profile.avatar = avatar.and_then(|value| {
            let trimmed = value.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        });
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "UPDATE profile SET nickname = ?1, listen_port = ?2, avatar = ?3 WHERE id = 1",
            params![profile.nickname, profile.listen_port, profile.avatar],
        )
        .map_err(|err| format!("更新本机资料失败：{err}"))?;
        Ok(profile)
    }

    pub fn apply_admin_nickname(
        &self,
        nickname: &str,
        nickname_locked: Option<bool>,
    ) -> Result<Profile, String> {
        let mut profile = self.get_or_create_profile()?;
        profile.nickname = nickname.trim().to_string();
        if let Some(locked) = nickname_locked {
            profile.nickname_locked = locked;
        }
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "UPDATE profile SET nickname = ?1, nickname_locked = ?2 WHERE id = 1",
            params![
                profile.nickname,
                if profile.nickname_locked { 1 } else { 0 }
            ],
        )
        .map_err(|err| format!("应用管理员昵称失败：{err}"))?;
        Ok(profile)
    }

    pub fn upsert_peer(&self, peer: &Peer) -> Result<(), String> {
        let normalized = Peer {
            device_id: normalize_device_id(&peer.device_id),
            nickname: peer.nickname.trim().to_string(),
            note: peer.note.clone(),
            avatar: peer.avatar.clone(),
            address: peer.address.trim().to_string(),
            port: peer.port,
            online: peer.online,
            last_seen_at: peer.last_seen_at,
            client_kind: normalize_client_kind(&peer.client_kind),
            supports_chat: peer.supports_chat,
            nickname_locked: peer.nickname_locked,
            build_version: peer.build_version.trim().to_string(),
            build_timestamp: peer.build_timestamp,
            platform_os: peer.platform_os.trim().to_ascii_lowercase(),
        };
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let duplicate_ids = find_duplicate_peer_ids(&conn, &normalized)?;
        for duplicate_id in duplicate_ids {
            conn.execute(
                "DELETE FROM peers WHERE device_id = ?1",
                params![&duplicate_id],
            )
            .map_err(|err| format!("清理重复设备失败：{err}"))?;
            conn.execute(
                "DELETE FROM conversations WHERE kind = 'direct' AND id = ?1",
                params![duplicate_id],
            )
            .map_err(|err| format!("清理重复会话失败：{err}"))?;
        }
        conn.execute(
            "
            INSERT INTO peers (device_id, nickname, avatar, address, port, online, last_seen_at, client_kind, supports_chat, nickname_locked, build_version, build_timestamp, platform_os)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(device_id) DO UPDATE SET
                nickname = excluded.nickname,
                avatar = COALESCE(excluded.avatar, peers.avatar),
                address = excluded.address,
                port = excluded.port,
                online = excluded.online,
                last_seen_at = excluded.last_seen_at,
                client_kind = excluded.client_kind,
                supports_chat = excluded.supports_chat,
                nickname_locked = excluded.nickname_locked,
                build_version = excluded.build_version,
                build_timestamp = excluded.build_timestamp,
                platform_os = excluded.platform_os
            ",
            params![
                normalized.device_id,
                normalized.nickname,
                normalized.avatar,
                normalized.address,
                normalized.port,
                if normalized.online { 1 } else { 0 },
                normalized.last_seen_at,
                normalized.client_kind,
                if normalized.supports_chat { 1 } else { 0 },
                if normalized.nickname_locked { 1 } else { 0 },
                normalized.build_version,
                normalized.build_timestamp,
                normalized.platform_os
            ],
        )
        .map_err(|err| format!("保存局域网设备失败：{err}"))?;
        drop(conn);
        if normalized.supports_chat {
            self.ensure_direct_conversation(&normalized)
        } else {
            Ok(())
        }
    }

    pub fn update_peer_avatar(
        &self,
        device_id: &str,
        avatar: Option<String>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "UPDATE peers SET avatar = ?1 WHERE device_id = ?2",
            params![avatar, normalize_device_id(device_id)],
        )
        .map_err(|err| format!("更新设备头像失败：{err}"))?;
        Ok(())
    }

    pub fn get_peer(&self, device_id: &str) -> Result<Option<Peer>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.query_row(
            "SELECT p.device_id, p.nickname, dn.note, p.avatar, p.address, p.port, p.online, p.last_seen_at, p.client_kind, p.supports_chat, p.nickname_locked, p.build_version, p.build_timestamp, p.platform_os
             FROM peers p LEFT JOIN device_notes dn ON lower(dn.device_id) = lower(p.device_id)
             WHERE p.device_id = ?1",
            params![normalize_device_id(device_id)],
            |row| {
                Ok(Peer {
                    device_id: row.get(0)?,
                    nickname: row.get(1)?,
                    note: row.get(2)?,
                    avatar: row.get(3)?,
                    address: row.get(4)?,
                    port: row.get::<_, i64>(5)? as u16,
                    online: row.get::<_, i64>(6)? == 1,
                    last_seen_at: row.get(7)?,
                    client_kind: row.get(8)?,
                    supports_chat: row.get::<_, i64>(9)? == 1,
                    nickname_locked: row.get::<_, i64>(10)? == 1,
                    build_version: row.get(11)?,
                    build_timestamp: row.get(12)?,
                    platform_os: row.get(13)?,
                })
            },
        )
        .optional()
        .map_err(|err| format!("读取局域网设备失败：{err}"))
    }

    pub fn list_peers(&self) -> Result<Vec<Peer>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT p.device_id, p.nickname, dn.note, p.avatar, p.address, p.port, p.online, p.last_seen_at, p.client_kind, p.supports_chat, p.nickname_locked, p.build_version, p.build_timestamp, p.platform_os
                 FROM peers p LEFT JOIN device_notes dn ON lower(dn.device_id) = lower(p.device_id)
                 ORDER BY p.online DESC,
                          CASE WHEN trim(COALESCE(dn.note, '')) <> '' THEN 0 ELSE 1 END,
                          lower(COALESCE(NULLIF(trim(dn.note), ''), p.nickname)), lower(p.device_id)",
            )
            .map_err(|err| format!("读取局域网设备失败：{err}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Peer {
                    device_id: row.get(0)?,
                    nickname: row.get(1)?,
                    note: row.get(2)?,
                    avatar: row.get(3)?,
                    address: row.get(4)?,
                    port: row.get::<_, i64>(5)? as u16,
                    online: row.get::<_, i64>(6)? == 1,
                    last_seen_at: row.get(7)?,
                    client_kind: row.get(8)?,
                    supports_chat: row.get::<_, i64>(9)? == 1,
                    nickname_locked: row.get::<_, i64>(10)? == 1,
                    build_version: row.get(11)?,
                    build_timestamp: row.get(12)?,
                    platform_os: row.get(13)?,
                })
            })
            .map_err(|err| format!("读取局域网设备失败：{err}"))?;
        let peers = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析局域网设备失败：{err}"))?;
        Ok(dedupe_peer_list(peers))
    }

    pub fn delete_peer(&self, device_id: &str) -> Result<(), String> {
        let normalized_id = normalize_device_id(device_id);
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "DELETE FROM peers WHERE device_id = ?1",
            params![&normalized_id],
        )
        .map_err(|err| format!("删除设备失败：{err}"))?;
        conn.execute(
            "DELETE FROM conversations WHERE kind = 'direct' AND id = ?1",
            params![normalized_id],
        )
        .map_err(|err| format!("删除设备会话失败：{err}"))?;
        conn.execute(
            "DELETE FROM device_notes WHERE lower(device_id) = lower(?1)",
            params![normalized_id],
        )
        .map_err(|err| format!("删除设备备注失败：{err}"))?;
        Ok(())
    }

    pub fn update_peer_note(&self, device_id: &str, note: &str) -> Result<(), String> {
        let device_id = normalize_device_id(device_id);
        let note = note.trim();
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let exists = conn
            .query_row(
                "SELECT COUNT(1) FROM peers WHERE lower(device_id) = lower(?1)",
                params![device_id],
                |row| row.get::<_, i64>(0),
            )
            .map_err(|err| format!("检查设备备注失败：{err}"))?
            > 0;
        if !exists {
            return Err("未找到该设备，无法保存备注".to_string());
        }
        if note.is_empty() {
            conn.execute(
                "DELETE FROM device_notes WHERE lower(device_id) = lower(?1)",
                params![device_id],
            )
            .map_err(|err| format!("清除设备备注失败：{err}"))?;
        } else {
            conn.execute(
                "INSERT INTO device_notes (device_id, note, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(device_id) DO UPDATE SET note = excluded.note, updated_at = excluded.updated_at",
                params![device_id, note, chrono::Utc::now().timestamp_millis()],
            )
            .map_err(|err| format!("保存设备备注失败：{err}"))?;
        }
        Ok(())
    }

    pub fn mark_stale_peers_offline(&self, older_than: i64) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare("SELECT device_id FROM peers WHERE online = 1 AND last_seen_at < ?1")
            .map_err(|err| format!("读取超时设备失败：{err}"))?;
        let ids = stmt
            .query_map(params![older_than], |row| row.get::<_, String>(0))
            .map_err(|err| format!("读取超时设备失败：{err}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析超时设备失败：{err}"))?;
        drop(stmt);
        for id in &ids {
            conn.execute(
                "UPDATE peers SET online = 0 WHERE device_id = ?1",
                params![id],
            )
            .map_err(|err| format!("更新设备离线状态失败：{err}"))?;
        }
        Ok(ids)
    }
    pub fn list_conversations(&self) -> Result<Vec<Conversation>, String> {
        self.ensure_default_group(chrono::Utc::now().timestamp_millis())?;
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.title, c.kind, c.peer_device_id, c.updated_at, c.unread_count,
                        pc.owner_device_id, CASE WHEN pc.id IS NULL THEN 0 ELSE 1 END
                 FROM conversations c
                 LEFT JOIN private_channels pc ON pc.id = c.id
                 ORDER BY c.updated_at DESC, c.title ASC",
            )
            .map_err(|err| format!("读取会话失败：{err}"))?;
        let rows = stmt
            .query_map([], |row| {
                let kind: String = row.get(2)?;
                let is_private = row.get::<_, i64>(7)? == 1;
                Ok(Conversation {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    kind: if kind == "group" {
                        ConversationKind::Group
                    } else {
                        ConversationKind::Direct
                    },
                    peer_device_id: row.get(3)?,
                    updated_at: row.get(4)?,
                    unread_count: row.get::<_, i64>(5)? as u32,
                    is_private,
                    owner_device_id: row.get(6)?,
                })
            })
            .map_err(|err| format!("读取会话失败：{err}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析会话失败：{err}"))
    }

    pub fn delete_direct_conversation(&self, conversation_id: &str) -> Result<bool, String> {
        let conversation_id = conversation_id.trim();
        if conversation_id.is_empty() {
            return Err("会话标识不能为空".to_string());
        }
        let mut conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let transaction = conn
            .transaction()
            .map_err(|err| format!("开始删除单聊失败：{err}"))?;
        let kind = transaction
            .query_row(
                "SELECT kind FROM conversations WHERE id = ?1",
                params![conversation_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|err| format!("读取会话类型失败：{err}"))?;
        let Some(kind) = kind else {
            return Ok(false);
        };
        if kind != "direct" {
            return Err("只能删除单聊会话".to_string());
        }
        transaction
            .execute(
                "DELETE FROM messages WHERE conversation_id = ?1",
                params![conversation_id],
            )
            .map_err(|err| format!("删除单聊消息失败：{err}"))?;
        transaction
            .execute(
                "DELETE FROM conversations WHERE id = ?1",
                params![conversation_id],
            )
            .map_err(|err| format!("删除单聊会话失败：{err}"))?;
        transaction
            .commit()
            .map_err(|err| format!("提交删除单聊失败：{err}"))?;
        Ok(true)
    }

    pub fn list_game_stats(&self) -> Result<Vec<GameStatsRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, game, device_id, nickname, total_games, wins, updated_at FROM game_stats ORDER BY game, updated_at DESC")
            .map_err(|err| format!("读取游戏排行榜失败：{err}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(GameStatsRecord {
                    id: row.get(0)?,
                    game: row.get(1)?,
                    device_id: row.get(2)?,
                    nickname: row.get(3)?,
                    total_games: row.get(4)?,
                    wins: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|err| format!("读取游戏排行榜失败：{err}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析游戏排行榜失败：{err}"))
    }

    pub fn upsert_game_stats(
        &self,
        records: &[GameStatsRecord],
    ) -> Result<Vec<GameStatsRecord>, String> {
        let mut conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let transaction = conn
            .transaction()
            .map_err(|err| format!("开始保存游戏排行榜失败：{err}"))?;
        for record in records {
            if record.id.trim().is_empty()
                || record.device_id.trim().is_empty()
                || record.wins > record.total_games
            {
                continue;
            }
            transaction.execute(
                "INSERT INTO game_stats (id, game, device_id, nickname, total_games, wins, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET game=excluded.game, device_id=excluded.device_id,
                   nickname=excluded.nickname, total_games=excluded.total_games, wins=excluded.wins, updated_at=excluded.updated_at
                 WHERE excluded.total_games > game_stats.total_games
                    OR (excluded.total_games = game_stats.total_games AND excluded.wins > game_stats.wins)
                    OR (excluded.total_games = game_stats.total_games AND excluded.wins = game_stats.wins AND excluded.updated_at > game_stats.updated_at)",
                params![record.id, record.game, record.device_id, record.nickname, record.total_games, record.wins, record.updated_at],
            ).map_err(|err| format!("保存游戏排行榜失败：{err}"))?;
        }
        transaction
            .commit()
            .map_err(|err| format!("提交游戏排行榜失败：{err}"))?;
        drop(conn);
        self.list_game_stats()
    }

    pub fn list_minesweeper_leaderboard(
        &self,
    ) -> Result<Vec<MinesweeperLeaderboardRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn.prepare(
            "SELECT id, device_id, nickname, difficulty_key, difficulty_label, width, height, mines, elapsed_ms, moves, finished_at
             FROM minesweeper_leaderboard ORDER BY difficulty_key, elapsed_ms, finished_at"
        ).map_err(|err| format!("读取扫雷排行榜失败：{err}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(MinesweeperLeaderboardRecord {
                    id: row.get(0)?,
                    device_id: row.get(1)?,
                    nickname: row.get(2)?,
                    difficulty_key: row.get(3)?,
                    difficulty_label: row.get(4)?,
                    width: row.get(5)?,
                    height: row.get(6)?,
                    mines: row.get(7)?,
                    elapsed_ms: row.get(8)?,
                    moves: row.get(9)?,
                    finished_at: row.get(10)?,
                })
            })
            .map_err(|err| format!("读取扫雷排行榜失败：{err}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析扫雷排行榜失败：{err}"))
    }

    pub fn upsert_minesweeper_leaderboard(
        &self,
        records: &[MinesweeperLeaderboardRecord],
    ) -> Result<Vec<MinesweeperLeaderboardRecord>, String> {
        let mut conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let transaction = conn
            .transaction()
            .map_err(|err| format!("开始保存扫雷排行榜失败：{err}"))?;
        for record in records {
            if record.id.trim().is_empty()
                || record.device_id.trim().is_empty()
                || record.elapsed_ms == 0
            {
                continue;
            }
            transaction.execute(
                "INSERT INTO minesweeper_leaderboard (id, device_id, nickname, difficulty_key, difficulty_label, width, height, mines, elapsed_ms, moves, finished_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET device_id=excluded.device_id, nickname=excluded.nickname,
                   difficulty_key=excluded.difficulty_key, difficulty_label=excluded.difficulty_label,
                   width=excluded.width, height=excluded.height, mines=excluded.mines, elapsed_ms=excluded.elapsed_ms,
                   moves=excluded.moves, finished_at=excluded.finished_at
                 WHERE excluded.elapsed_ms < minesweeper_leaderboard.elapsed_ms
                    OR (excluded.elapsed_ms = minesweeper_leaderboard.elapsed_ms AND excluded.finished_at > minesweeper_leaderboard.finished_at)",
                params![record.id, record.device_id, record.nickname, record.difficulty_key, record.difficulty_label,
                    record.width, record.height, record.mines, record.elapsed_ms, record.moves, record.finished_at],
            ).map_err(|err| format!("保存扫雷排行榜失败：{err}"))?;
        }
        transaction
            .commit()
            .map_err(|err| format!("提交扫雷排行榜失败：{err}"))?;
        drop(conn);
        self.list_minesweeper_leaderboard()
    }

    pub fn save_message(&self, message: &Message) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "
            INSERT INTO messages (id, conversation_id, sender_device_id, content, message_type, file_name, file_size, file_url, file_mime_type, file_duration_ms, status, simulation_operator_device_id, simulation_operator_nickname, simulation_display_label, simulation_created_at, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
            ON CONFLICT(id) DO UPDATE SET status = excluded.status
            ",
            params![
                message.id,
                message.conversation_id,
                message.sender_device_id,
                message.content,
                message.message_type.as_str(),
                message.file_meta.as_ref().map(|meta| meta.name.as_str()),
                message.file_meta.as_ref().map(|meta| meta.size as i64),
                message.file_meta.as_ref().map(|meta| meta.url.as_str()),
                message.file_meta.as_ref().and_then(|meta| meta.mime_type.as_deref()),
                message.file_meta.as_ref().and_then(|meta| meta.duration_ms.map(|value| value as i64)),
                message.status.as_str(),
                message.simulation.as_ref().map(|meta| meta.operator_device_id.as_str()),
                message.simulation.as_ref().map(|meta| meta.operator_nickname.as_str()),
                message.simulation.as_ref().map(|meta| i64::from(meta.display_label)),
                message.simulation.as_ref().map(|meta| meta.created_at),
                message.created_at
            ],
        )
        .map_err(|err| format!("保存消息失败：{err}"))?;
        conn.execute(
            "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
            params![message.created_at, message.conversation_id],
        )
        .ok();
        Ok(())
    }

    pub fn save_simulation_audit(&self, audit: &SimulationAudit) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "INSERT INTO simulation_audits (id, operator_device_id, operator_nickname, simulated_device_id, action_kind, target_id, display_label, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![audit.id, audit.operator_device_id, audit.operator_nickname, audit.simulated_device_id, audit.action_kind, audit.target_id, i64::from(audit.display_label), audit.content, audit.created_at],
        )
        .map_err(|err| format!("保存模拟操作审计失败：{err}"))?;
        Ok(())
    }

    pub fn upsert_admin_notification(
        &self,
        frame: &AdminNotificationFrame,
    ) -> Result<AdminNotificationRecord, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "INSERT INTO admin_notifications (notification_id, target_device_id, title, content, template, support_url, display_mode, deadline_at, timeout_policy, force_open_main_window, issued_by_device_id, issued_by_nickname, created_at, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'pending')
             ON CONFLICT(notification_id) DO UPDATE SET title=excluded.title, content=excluded.content, support_url=excluded.support_url, deadline_at=excluded.deadline_at, timeout_policy=excluded.timeout_policy, force_open_main_window=excluded.force_open_main_window",
            params![frame.notification_id, frame.target_device_id, frame.title, frame.content, frame.template, frame.support_url, frame.display_mode, frame.deadline_at, frame.timeout_policy, if frame.force_open_main_window { 1 } else { 0 }, frame.issued_by_device_id, frame.issued_by_nickname, frame.created_at],
        ).map_err(|err| format!("保存超管通知失败：{err}"))?;
        Self::read_admin_notification(&conn, &frame.notification_id)
    }

    pub fn list_admin_notifications(&self) -> Result<Vec<AdminNotificationRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        self.resolve_admin_notification_timeouts_locked(&conn)?;
        let mut stmt = conn.prepare("SELECT notification_id,target_device_id,title,content,template,support_url,display_mode,deadline_at,timeout_policy,force_open_main_window,issued_by_device_id,issued_by_nickname,created_at,status,submitted_at,decided_at,decision_by_device_id,decision_by_nickname FROM admin_notifications ORDER BY created_at DESC")
            .map_err(|err| format!("读取超管通知失败：{err}"))?;
        let rows = stmt
            .query_map([], Self::admin_notification_from_row)
            .map_err(|err| format!("读取超管通知失败：{err}"))?;
        let records = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析超管通知失败：{err}"))?;
        Ok(records)
    }

    pub fn submit_admin_notification(
        &self,
        notification_id: &str,
        device_id: &str,
        nickname: &str,
        submitted_at: i64,
    ) -> Result<AdminNotificationRecord, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        self.resolve_admin_notification_timeouts_locked(&conn)?;
        let record = Self::read_admin_notification(&conn, notification_id)?;
        if normalize_device_id(&record.target_device_id) != normalize_device_id(device_id) {
            return Err("该通知不属于本机".to_string());
        }
        if !matches!(
            record.status.as_str(),
            "pending" | "rejected" | "expired_locked"
        ) {
            return Err("该通知当前不能提交确认".to_string());
        }
        conn.execute("UPDATE admin_notifications SET status='submitted', submitted_at=?1 WHERE notification_id=?2", params![submitted_at, notification_id])
            .map_err(|err| format!("提交通知确认失败：{err}"))?;
        let _ = nickname;
        Self::read_admin_notification(&conn, notification_id)
    }

    pub fn decide_admin_notification(
        &self,
        frame: &AdminNotificationDecisionFrame,
    ) -> Result<AdminNotificationRecord, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let status = match frame.decision.as_str() {
            "approved" => "approved",
            "rejected" => "rejected",
            "revoked" => "revoked",
            _ => return Err("无效的通知审核结果".to_string()),
        };
        conn.execute("UPDATE admin_notifications SET status=?1, decided_at=?2, decision_by_device_id=?3, decision_by_nickname=?4 WHERE notification_id=?5", params![status, frame.decided_at, frame.decided_by_device_id, frame.decided_by_nickname, frame.notification_id])
            .map_err(|err| format!("更新通知审核结果失败：{err}"))?;
        Self::read_admin_notification(&conn, &frame.notification_id)
    }

    fn resolve_admin_notification_timeouts_locked(&self, conn: &Connection) -> Result<(), String> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute("UPDATE admin_notifications SET status=CASE WHEN timeout_policy='auto_release' THEN 'expired_released' ELSE 'expired_locked' END WHERE deadline_at IS NOT NULL AND deadline_at <= ?1 AND status IN ('pending','submitted','rejected')", params![now])
            .map_err(|err| format!("处理通知超时失败：{err}"))?;
        Ok(())
    }

    fn read_admin_notification(
        conn: &Connection,
        notification_id: &str,
    ) -> Result<AdminNotificationRecord, String> {
        conn.query_row("SELECT notification_id,target_device_id,title,content,template,support_url,display_mode,deadline_at,timeout_policy,force_open_main_window,issued_by_device_id,issued_by_nickname,created_at,status,submitted_at,decided_at,decision_by_device_id,decision_by_nickname FROM admin_notifications WHERE notification_id=?1", params![notification_id], Self::admin_notification_from_row)
            .map_err(|err| format!("读取超管通知失败：{err}"))
    }

    fn admin_notification_from_row(
        row: &rusqlite::Row<'_>,
    ) -> rusqlite::Result<AdminNotificationRecord> {
        Ok(AdminNotificationRecord {
            notification_id: row.get(0)?,
            target_device_id: row.get(1)?,
            title: row.get(2)?,
            content: row.get(3)?,
            template: row.get(4)?,
            support_url: row.get(5)?,
            display_mode: row.get(6)?,
            deadline_at: row.get(7)?,
            timeout_policy: row.get(8)?,
            force_open_main_window: row.get::<_, i64>(9)? != 0,
            issued_by_device_id: row.get(10)?,
            issued_by_nickname: row.get(11)?,
            created_at: row.get(12)?,
            status: row.get(13)?,
            submitted_at: row.get(14)?,
            decided_at: row.get(15)?,
            decision_by_device_id: row.get(16)?,
            decision_by_nickname: row.get(17)?,
        })
    }

    pub fn update_message_status(
        &self,
        message_id: &str,
        status: MessageStatus,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "UPDATE messages SET status = ?1 WHERE id = ?2",
            params![status.as_str(), message_id],
        )
        .map_err(|err| format!("更新消息状态失败：{err}"))?;
        Ok(())
    }

    pub fn update_message_after_recall(&self, message_id: &str) -> Result<Option<Message>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "UPDATE messages SET content = '消息已撤回', message_type = 'system', file_name = NULL, file_size = NULL, file_url = NULL, file_mime_type = NULL, file_duration_ms = NULL, status = 'delivered' WHERE id = ?1",
            params![message_id],
        )
        .map_err(|err| format!("撤回消息失败：{err}"))?;
        conn.query_row(
            "SELECT id, conversation_id, sender_device_id, content, message_type, file_name, file_size, file_url, file_mime_type, file_duration_ms, status, simulation_operator_device_id, simulation_operator_nickname, simulation_display_label, simulation_created_at, created_at
             FROM messages WHERE id = ?1",
            params![message_id],
            |row| {
                let message_type: String = row.get(4)?;
                let status: String = row.get(10)?;
                Ok(Message {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    sender_device_id: row.get(2)?,
                    content: row.get(3)?,
                    message_type: MessageType::from_str(&message_type),
                    file_meta: None,
                    status: MessageStatus::from_str(&status),
                    simulation: simulation_meta_from_row(row, 11)?,
                    created_at: row.get(15)?,
                })
            },
        )
        .optional()
        .map_err(|err| format!("读取撤回消息失败：{err}"))
    }

    pub fn list_messages_page(
        &self,
        conversation_id: &str,
        before_created_at: Option<i64>,
        limit: i64,
    ) -> Result<Vec<Message>, String> {
        let limit = limit.clamp(1, 100);
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, conversation_id, sender_device_id, content, message_type, file_name, file_size, file_url, file_mime_type, file_duration_ms, status, simulation_operator_device_id, simulation_operator_nickname, simulation_display_label, simulation_created_at, created_at
                 FROM (SELECT id, conversation_id, sender_device_id, content, message_type, file_name, file_size, file_url, file_mime_type, file_duration_ms, status, simulation_operator_device_id, simulation_operator_nickname, simulation_display_label, simulation_created_at, created_at
                       FROM messages WHERE conversation_id = ?1 AND (?2 IS NULL OR created_at < ?2) ORDER BY created_at DESC LIMIT ?3)
                 ORDER BY created_at ASC",
            )
            .map_err(|err| format!("读取消息失败：{err}"))?;
        let rows = stmt
            .query_map(params![conversation_id, before_created_at, limit], |row| {
                let message_type: String = row.get(4)?;
                let status: String = row.get(10)?;
                let file_name: Option<String> = row.get(5)?;
                let file_size: Option<i64> = row.get(6)?;
                let file_url: Option<String> = row.get(7)?;
                let file_mime_type: Option<String> = row.get(8)?;
                let file_duration_ms: Option<i64> = row.get(9)?;
                Ok(Message {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    sender_device_id: row.get(2)?,
                    content: row.get(3)?,
                    message_type: MessageType::from_str(&message_type),
                    file_meta: match (file_name, file_size, file_url) {
                        (Some(name), Some(size), Some(url)) => Some(FileMeta {
                            name,
                            size: size as u64,
                            url,
                            mime_type: file_mime_type,
                            duration_ms: file_duration_ms.map(|value| value as u64),
                        }),
                        _ => None,
                    },
                    status: MessageStatus::from_str(&status),
                    simulation: simulation_meta_from_row(row, 11)?,
                    created_at: row.get(15)?,
                })
            })
            .map_err(|err| format!("读取消息失败：{err}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析消息失败：{err}"))
    }

    #[cfg(test)]
    pub fn list_messages(&self, conversation_id: &str) -> Result<Vec<Message>, String> {
        self.list_messages_page(conversation_id, None, 500)
    }

    pub fn get_conversation(&self, conversation_id: &str) -> Result<Option<Conversation>, String> {
        Ok(self
            .list_conversations()?
            .into_iter()
            .find(|conversation| conversation.id == conversation_id))
    }

    pub fn upsert_private_channel(
        &self,
        channel_id: &str,
        title: &str,
        owner_device_id: &str,
        owner_nickname: &str,
        channel_key: &str,
        key_version: u32,
        members: &[ChannelMemberSeed],
        updated_at: i64,
    ) -> Result<Conversation, String> {
        let channel_id = channel_id.trim();
        let title = title.trim();
        let owner_device_id = normalize_device_id(owner_device_id);
        let owner_nickname = owner_nickname.trim();
        if channel_id.is_empty() {
            return Err("频道 ID 不能为空".to_string());
        }
        if title.is_empty() {
            return Err("频道名称不能为空".to_string());
        }
        if owner_device_id.is_empty() {
            return Err("频道群主不能为空".to_string());
        }
        if channel_key.trim().is_empty() {
            return Err("频道密钥不能为空".to_string());
        }

        let mut unique_members: HashMap<String, ChannelMemberSeed> = HashMap::new();
        unique_members.insert(
            owner_device_id.clone(),
            ChannelMemberSeed {
                device_id: owner_device_id.clone(),
                nickname: owner_nickname.to_string(),
                avatar: None,
            },
        );
        for member in members {
            let device_id = normalize_device_id(&member.device_id);
            if device_id.is_empty() {
                continue;
            }
            unique_members.insert(
                device_id.clone(),
                ChannelMemberSeed {
                    device_id,
                    nickname: member.nickname.trim().to_string(),
                    avatar: member.avatar.clone(),
                },
            );
        }

        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "
            INSERT INTO private_channels (id, title, owner_device_id, owner_nickname, channel_key, key_version, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
            ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                owner_device_id = excluded.owner_device_id,
                owner_nickname = excluded.owner_nickname,
                channel_key = excluded.channel_key,
                key_version = excluded.key_version,
                updated_at = excluded.updated_at
            ",
            params![
                channel_id,
                title,
                owner_device_id,
                owner_nickname,
                channel_key.trim(),
                key_version as i64,
                updated_at
            ],
        )
        .map_err(|err| format!("保存私有频道失败：{err}"))?;
        conn.execute(
            "
            INSERT INTO conversations (id, title, kind, peer_device_id, updated_at, unread_count)
            VALUES (?1, ?2, 'group', NULL, ?3, 0)
            ON CONFLICT(id) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at
            ",
            params![channel_id, title, updated_at],
        )
        .map_err(|err| format!("保存私有频道会话失败：{err}"))?;
        for member in unique_members.values() {
            let nickname = if member.nickname.trim().is_empty() {
                "局域网成员"
            } else {
                member.nickname.trim()
            };
            conn.execute(
                "
                INSERT INTO channel_members (channel_id, device_id, nickname, avatar, invited_at)
                VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT(channel_id, device_id) DO UPDATE SET
                    nickname = excluded.nickname,
                    avatar = excluded.avatar,
                    invited_at = excluded.invited_at
                ",
                params![
                    channel_id,
                    member.device_id,
                    nickname,
                    member.avatar,
                    updated_at
                ],
            )
            .map_err(|err| format!("保存私有频道成员失败：{err}"))?;
        }
        drop(conn);
        self.get_conversation(channel_id)?
            .ok_or_else(|| "私有频道创建后未找到会话".to_string())
    }

    pub fn get_private_channel(
        &self,
        channel_id: &str,
    ) -> Result<Option<PrivateChannelRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.query_row(
            "SELECT id, title, owner_device_id, owner_nickname, channel_key, key_version, updated_at FROM private_channels WHERE id = ?1",
            params![channel_id],
            |row| {
                Ok(PrivateChannelRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    owner_device_id: row.get(2)?,
                    owner_nickname: row.get(3)?,
                    channel_key: row.get(4)?,
                    key_version: row.get::<_, i64>(5)? as u32,
                    updated_at: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|err| format!("读取私有频道失败：{err}"))
    }

    pub fn private_channel_key(&self, channel_id: &str) -> Result<Option<(String, u32)>, String> {
        Ok(self
            .get_private_channel(channel_id)?
            .map(|channel| (channel.channel_key, channel.key_version)))
    }

    pub fn list_channel_members(&self, channel_id: &str) -> Result<Vec<ChannelMember>, String> {
        let channel = self.get_private_channel(channel_id)?;
        let owner_device_id = channel
            .as_ref()
            .map(|item| normalize_device_id(&item.owner_device_id))
            .unwrap_or_default();
        let local_device_id = self
            .get_profile()?
            .map(|profile| normalize_device_id(&profile.device_id))
            .unwrap_or_default();
        let now = chrono::Utc::now().timestamp_millis();
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT cm.channel_id, cm.device_id, cm.nickname, cm.avatar, cm.muted,
                        CASE WHEN replace(replace(lower(cm.device_id), ':', ''), '-', '') = replace(replace(lower(?3), ':', ''), '-', '') THEN 1 ELSE COALESCE(p.online, 0) END,
                        CASE WHEN replace(replace(lower(cm.device_id), ':', ''), '-', '') = replace(replace(lower(?3), ':', ''), '-', '') THEN ?4 ELSE COALESCE(p.last_seen_at, cm.invited_at) END
                 FROM channel_members cm
                 LEFT JOIN peers p ON replace(replace(lower(p.device_id), ':', ''), '-', '') = replace(replace(lower(cm.device_id), ':', ''), '-', '')
                 WHERE cm.channel_id = ?1
                 ORDER BY CASE WHEN replace(replace(lower(cm.device_id), ':', ''), '-', '') = replace(replace(lower(?2), ':', ''), '-', '') THEN 0 ELSE 1 END, cm.nickname ASC",
            )
            .map_err(|err| format!("读取频道成员失败：{err}"))?;
        let rows = stmt
            .query_map(
                params![channel_id, owner_device_id, local_device_id, now],
                |row| {
                    let device_id: String = row.get(1)?;
                    Ok(ChannelMember {
                        channel_id: row.get(0)?,
                        device_id: device_id.clone(),
                        nickname: row.get(2)?,
                        avatar: row.get(3)?,
                        muted: row.get::<_, i64>(4)? == 1,
                        online: row.get::<_, i64>(5)? == 1,
                        last_seen_at: row.get(6)?,
                        is_owner: normalize_device_id(&device_id) == owner_device_id,
                    })
                },
            )
            .map_err(|err| format!("读取频道成员失败：{err}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("解析频道成员失败：{err}"))
    }

    pub fn remove_private_channel_member(
        &self,
        channel_id: &str,
        member_device_id: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "DELETE FROM channel_members WHERE channel_id = ?1 AND replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?2), ':', ''), '-', '')",
            params![channel_id, normalize_device_id(member_device_id)],
        )
        .map_err(|err| format!("移除频道成员失败：{err}"))?;
        Ok(())
    }

    pub fn add_private_channel_member(
        &self,
        channel_id: &str,
        member: &ChannelMemberSeed,
        updated_at: i64,
    ) -> Result<(), String> {
        let channel_id = channel_id.trim();
        let device_id = normalize_device_id(&member.device_id);
        if channel_id.is_empty() {
            return Err("频道 ID 不能为空".to_string());
        }
        if device_id.is_empty() {
            return Err("频道成员不能为空".to_string());
        }
        let nickname = if member.nickname.trim().is_empty() {
            "局域网成员"
        } else {
            member.nickname.trim()
        };
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM private_channels WHERE id = ?1",
                params![channel_id],
                |row| row.get(0),
            )
            .map_err(|err| format!("检查私有频道失败：{err}"))?;
        if exists == 0 {
            return Err("私有频道不存在".to_string());
        }
        conn.execute(
            "
            INSERT INTO channel_members (channel_id, device_id, nickname, avatar, invited_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(channel_id, device_id) DO UPDATE SET
                nickname = excluded.nickname,
                avatar = excluded.avatar,
                invited_at = excluded.invited_at
            ",
            params![
                channel_id,
                device_id,
                nickname,
                member.avatar.clone(),
                updated_at
            ],
        )
        .map_err(|err| format!("保存私有频道成员失败：{err}"))?;
        conn.execute(
            "UPDATE private_channels SET updated_at = ?1 WHERE id = ?2",
            params![updated_at, channel_id],
        )
        .ok();
        conn.execute(
            "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
            params![updated_at, channel_id],
        )
        .ok();
        Ok(())
    }
    pub fn set_private_channel_member_muted(
        &self,
        channel_id: &str,
        member_device_id: &str,
        muted: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "UPDATE channel_members SET muted = ?1 WHERE channel_id = ?2 AND replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?3), ':', ''), '-', '')",
            params![if muted { 1 } else { 0 }, channel_id, normalize_device_id(member_device_id)],
        )
        .map_err(|err| format!("更新频道成员禁言失败：{err}"))?;
        Ok(())
    }

    pub fn is_private_channel_member_muted(
        &self,
        channel_id: &str,
        member_device_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let muted = conn
            .query_row(
                "SELECT muted FROM channel_members WHERE channel_id = ?1 AND replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?2), ':', ''), '-', '')",
                params![channel_id, normalize_device_id(member_device_id)],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(|err| format!("检查频道成员禁言失败：{err}"))?
            .unwrap_or(0);
        Ok(muted == 1)
    }

    pub fn set_channel_mute(
        &self,
        channel_id: &str,
        device_id: &str,
        muted: bool,
        updated_at: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "INSERT INTO channel_mutes (channel_id, device_id, muted, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(channel_id, device_id) DO UPDATE SET muted = excluded.muted, updated_at = excluded.updated_at",
            params![channel_id, normalize_device_id(device_id), if muted { 1 } else { 0 }, updated_at],
        )
        .map_err(|err| format!("保存频道禁言失败：{err}"))?;
        Ok(())
    }

    pub fn is_channel_muted(&self, channel_id: &str, device_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let muted = conn
            .query_row(
                "SELECT muted FROM channel_mutes WHERE channel_id = ?1 AND lower(device_id) = lower(?2)",
                params![channel_id, normalize_device_id(device_id)],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(|err| format!("检查频道禁言失败：{err}"))?
            .unwrap_or(0);
        Ok(muted == 1)
    }

    pub fn delete_private_channel(&self, channel_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "DELETE FROM channel_members WHERE channel_id = ?1",
            params![channel_id],
        )
        .map_err(|err| format!("删除频道成员失败：{err}"))?;
        conn.execute(
            "DELETE FROM private_channels WHERE id = ?1",
            params![channel_id],
        )
        .map_err(|err| format!("删除私有频道失败：{err}"))?;
        conn.execute(
            "DELETE FROM messages WHERE conversation_id = ?1",
            params![channel_id],
        )
        .ok();
        conn.execute(
            "DELETE FROM conversations WHERE id = ?1",
            params![channel_id],
        )
        .map_err(|err| format!("删除频道会话失败：{err}"))?;
        Ok(())
    }

    pub fn is_private_channel_member(
        &self,
        channel_id: &str,
        device_id: &str,
    ) -> Result<bool, String> {
        let normalized = normalize_device_id(device_id);
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM channel_members WHERE channel_id = ?1 AND replace(replace(lower(device_id), ':', ''), '-', '') = replace(replace(lower(?2), ':', ''), '-', '')",
                params![channel_id, normalized],
                |row| row.get(0),
            )
            .map_err(|err| format!("检查频道成员失败：{err}"))?;
        Ok(count > 0)
    }
    fn ensure_default_group(&self, updated_at: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "
            INSERT INTO conversations (id, title, kind, peer_device_id, updated_at, unread_count)
            VALUES (?1, '局域网频道', 'group', NULL, ?2, 0)
            ON CONFLICT(id) DO NOTHING
            ",
            params![DEFAULT_GROUP_ID, updated_at],
        )
        .map_err(|err| format!("初始化默认群聊失败：{err}"))?;
        Ok(())
    }

    fn ensure_direct_conversation(&self, peer: &Peer) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        conn.execute(
            "
            INSERT INTO conversations (id, title, kind, peer_device_id, updated_at, unread_count)
            VALUES (?1, ?2, 'direct', ?1, ?3, 0)
            ON CONFLICT(id) DO UPDATE SET title = excluded.title
            ",
            params![peer.device_id, peer.nickname, peer.last_seen_at],
        )
        .map_err(|err| format!("保存会话失败：{err}"))?;
        Ok(())
    }

    /// 彻底清除旧版视觉识别相关的 18 张表，并在同一把锁内执行 `secure_delete + VACUUM` 一次性擦除残留字节。
    ///
    /// 返回 `Ok(true)` 表示本次执行了删表或待完成的 VACUUM；`Ok(false)` 表示无遗留数据需要清理。
    /// 若删表成功但 VACUUM 失败，`PRAGMA user_version` 会保留为 73，下次启动自动重试压缩。
    pub fn purge_legacy_vision_data(&self) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁已损坏".to_string())?;
        if !drop_legacy_vision_tables_locked(&conn)? {
            return Ok(false);
        }
        conn.execute_batch("VACUUM;")
            .map_err(|err| format!("压缩清理后的数据库失败：{err}"))?;
        conn.execute_batch("PRAGMA user_version = 0;")
            .map_err(|err| format!("重置数据库清理标记失败：{err}"))?;
        Ok(true)
    }
}

/// 在已持有数据库连接锁的前提下，按固定 18 张表清单删表并设置 `PRAGMA user_version = 73`。
///
/// 返回 `Ok(true)` 表示存在旧表或待压缩标记、需要继续执行 VACUUM；`Ok(false)` 表示无需清理。
fn drop_legacy_vision_tables_locked(conn: &Connection) -> Result<bool, String> {
    // 1. 仅按固定清单检查旧表是否存在，以及上次是否遗留未完成的 VACUUM 标记
    let placeholders = (1..=LEGACY_VISION_TABLES.len())
        .map(|idx| format!("?{idx}"))
        .collect::<Vec<_>>()
        .join(", ");
    let check_sql = format!(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ({placeholders})"
    );
    let existing_tables: i64 = conn
        .query_row(
            &check_sql,
            rusqlite::params_from_iter(LEGACY_VISION_TABLES.iter()),
            |row| row.get(0),
        )
        .map_err(|err| format!("检查旧版视觉数据表失败：{err}"))?;
    let user_version: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| format!("读取数据库版本标记失败：{err}"))?;

    if existing_tables == 0 && user_version != PENDING_VISION_VACUUM_USER_VERSION {
        return Ok(false);
    }

    // 2. 开启安全删除，确保删表时释放的页被清零覆盖
    conn.execute_batch("PRAGMA secure_delete = ON;")
        .map_err(|err| format!("开启数据库安全删除失败：{err}"))?;

    // 3. 在单个事务内按子表到父表顺序删表，并写入待压缩标记 73
    if existing_tables > 0 {
        let mut drop_batch = String::from("BEGIN IMMEDIATE;\n");
        for table in LEGACY_VISION_TABLES {
            drop_batch.push_str(&format!("DROP TABLE IF EXISTS \"{table}\";\n"));
        }
        drop_batch.push_str(&format!(
            "PRAGMA user_version = {PENDING_VISION_VACUUM_USER_VERSION};\nCOMMIT;"
        ));
        if let Err(err) = conn.execute_batch(&drop_batch) {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(format!("清理旧版视觉数据表失败：{err}"));
        }
    }

    Ok(true)
}

/// v0.7.2 及之前版本遗留的 18 张视觉识别相关表，按外键依赖从子表到父表排序，禁止按前缀模糊匹配。
const LEGACY_VISION_TABLES: [&str; 18] = [
    "camera_face_alert_feedbacks",
    "camera_face_alerts",
    "face_person_samples",
    "face_monitor_policies",
    "face_people",
    "vision_alert_feedbacks",
    "vision_alert_events",
    "person_embeddings_v2",
    "person_reference_images_v2",
    "vision_embedding_spaces",
    "vision_people_v2",
    "vision_model_profiles",
    "vision_background_jobs",
    "vision_profile_activations",
    "vision_runtime_state",
    "vision_remote_command_state",
    "vision_remote_command_nonces",
    "vision_schema_migrations",
];

/// 用 SQLite `user_version` 标记“已删旧视觉表、待 VACUUM 擦除残留字节”（对应 v0.7.3）。
const PENDING_VISION_VACUUM_USER_VERSION: i32 = 73;

fn simulation_meta_from_row(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> rusqlite::Result<Option<SimulationMeta>> {
    let operator_device_id: Option<String> = row.get(offset)?;
    let operator_nickname: Option<String> = row.get(offset + 1)?;
    let display_label: Option<i64> = row.get(offset + 2)?;
    let created_at: Option<i64> = row.get(offset + 3)?;
    match (
        operator_device_id,
        operator_nickname,
        display_label,
        created_at,
    ) {
        (
            Some(operator_device_id),
            Some(operator_nickname),
            Some(display_label),
            Some(created_at),
        ) => Ok(Some(SimulationMeta {
            operator_device_id,
            operator_nickname,
            display_label: display_label != 0,
            created_at,
        })),
        _ => Ok(None),
    }
}

fn find_duplicate_peer_ids(conn: &Connection, peer: &Peer) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT device_id FROM peers
             WHERE device_id <> ?1 AND (lower(device_id) = lower(?1) OR (address = ?2 AND port = ?3))",
        )
        .map_err(|err| format!("检查重复设备失败：{err}"))?;
    let rows = stmt
        .query_map(params![&peer.device_id, &peer.address, peer.port], |row| {
            row.get::<_, String>(0)
        })
        .map_err(|err| format!("检查重复设备失败：{err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("解析重复设备失败：{err}"))
}

fn dedupe_peer_list(peers: Vec<Peer>) -> Vec<Peer> {
    let mut seen_ids = HashSet::new();
    let mut seen_endpoints = HashSet::new();
    let mut result = Vec::new();
    for peer in peers {
        let id_key = normalize_device_id(&peer.device_id);
        let endpoint_key = format!("{}:{}", peer.address, peer.port);
        if seen_ids.contains(&id_key) || seen_endpoints.contains(&endpoint_key) {
            continue;
        }
        seen_ids.insert(id_key);
        seen_endpoints.insert(endpoint_key);
        result.push(peer);
    }
    result
}

fn normalize_client_kind(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        _ => "full".to_string(),
    }
}
pub fn system_login_nickname() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .map(|value| value.trim().to_string())
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "LanChat 用户".to_string())
}

fn default_nickname() -> String {
    system_login_nickname()
}
fn ensure_column(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|err| format!("检查数据库字段失败：{err}"))?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| format!("检查数据库字段失败：{err}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("检查数据库字段失败：{err}"))?;
    if !columns.iter().any(|name| name == column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )
        .map_err(|err| format!("升级数据库字段失败：{err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_profile_once() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");

        let first = storage.get_or_create_profile().expect("profile");
        let second = storage.get_or_create_profile().expect("profile");

        assert_eq!(first.device_id, second.device_id);
        assert!(!first.nickname.is_empty());
        assert!(first.listen_port > 0);
    }

    #[test]
    fn upserts_peer_and_lists_latest_value() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");

        storage
            .upsert_peer(&Peer {
                device_id: "peer-1".to_string(),
                nickname: "第一台".to_string(),
                note: None,
                avatar: None,
                address: "192.168.1.11".to_string(),
                port: 18145,
                online: true,
                last_seen_at: 10,
                client_kind: "full".to_string(),
                supports_chat: true,
                nickname_locked: false,
                build_version: "0.3.0+10".to_string(),
                build_timestamp: 10,
                platform_os: "windows".to_string(),
            })
            .expect("peer saved");
        storage
            .upsert_peer(&Peer {
                device_id: "peer-1".to_string(),
                nickname: "改名后".to_string(),
                note: None,
                avatar: Some("A".to_string()),
                address: "192.168.1.12".to_string(),
                port: 18146,
                online: true,
                last_seen_at: 20,
                client_kind: "full".to_string(),
                supports_chat: true,
                nickname_locked: true,
                build_version: "0.3.0+20".to_string(),
                build_timestamp: 20,
                platform_os: "windows".to_string(),
            })
            .expect("peer updated");

        let peers = storage.list_peers().expect("peers");
        let peer = storage
            .get_peer("peer-1")
            .expect("peer")
            .expect("peer exists");

        assert_eq!(1, peers.len());
        assert_eq!("改名后", peers[0].nickname);
        assert_eq!(Some("A".to_string()), peers[0].avatar);
        assert!(peers[0].nickname_locked);
        assert_eq!("0.3.0+20", peers[0].build_version);
        assert_eq!(20, peers[0].build_timestamp);
        assert_eq!("192.168.1.12", peers[0].address);
        assert_eq!(18146, peer.port);

        let mut heartbeat = peer.clone();
        heartbeat.avatar = None;
        heartbeat.last_seen_at = 30;
        storage.upsert_peer(&heartbeat).expect("heartbeat saved");
        assert_eq!(
            Some("A".to_string()),
            storage
                .get_peer("peer-1")
                .expect("peer")
                .expect("peer exists")
                .avatar
        );

        storage
            .update_peer_avatar("peer-1", None)
            .expect("avatar cleared");
        storage.upsert_peer(&heartbeat).expect("heartbeat saved");
        assert_eq!(
            None,
            storage
                .get_peer("peer-1")
                .expect("peer")
                .expect("peer exists")
                .avatar
        );
    }

    #[test]
    fn saves_and_lists_messages_by_conversation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        storage
            .upsert_peer(&Peer {
                device_id: "peer-1".to_string(),
                nickname: "同事".to_string(),
                note: None,
                avatar: None,
                address: "192.168.1.11".to_string(),
                port: 18145,
                online: true,
                last_seen_at: 10,
                client_kind: "full".to_string(),
                supports_chat: true,
                nickname_locked: false,
                build_version: "0.3.0+10".to_string(),
                build_timestamp: 10,
                platform_os: "windows".to_string(),
            })
            .expect("peer");

        storage
            .save_message(&Message {
                id: "msg-1".to_string(),
                conversation_id: "peer-1".to_string(),
                sender_device_id: "me".to_string(),
                content: "第一条".to_string(),
                message_type: MessageType::Text,
                file_meta: None,
                status: MessageStatus::Sent,
                simulation: None,
                created_at: 10,
            })
            .expect("message saved");
        storage
            .save_message(&Message {
                id: "msg-2".to_string(),
                conversation_id: "peer-1".to_string(),
                sender_device_id: "peer-1".to_string(),
                content: "第二条".to_string(),
                message_type: MessageType::Text,
                file_meta: None,
                status: MessageStatus::Delivered,
                simulation: Some(SimulationMeta {
                    operator_device_id: "admin-1".to_string(),
                    operator_nickname: "超级管理员".to_string(),
                    display_label: true,
                    created_at: 20,
                }),
                created_at: 20,
            })
            .expect("message saved");

        let messages = storage.list_messages("peer-1").expect("messages");

        assert_eq!(2, messages.len());
        assert_eq!("第一条", messages[0].content);
        assert_eq!(MessageStatus::Delivered, messages[1].status);
        assert_eq!(
            Some("admin-1"),
            messages[1]
                .simulation
                .as_ref()
                .map(|item| item.operator_device_id.as_str())
        );
    }

    #[test]
    fn deletes_only_local_direct_conversation_and_keeps_peer() {
        let temp = tempfile::tempdir().expect("tempdir");
        let storage = Storage::open(temp.path().join("lanchat.sqlite3")).expect("storage opens");
        let peer = Peer {
            device_id: "peer-delete".to_string(),
            nickname: "可删除同事".to_string(),
            note: None,
            avatar: None,
            address: "192.168.1.18".to_string(),
            port: 18145,
            online: true,
            last_seen_at: 10,
            client_kind: "full".to_string(),
            supports_chat: true,
            nickname_locked: false,
            build_version: "0.7.1".to_string(),
            build_timestamp: 10,
            platform_os: "windows".to_string(),
        };
        storage.upsert_peer(&peer).expect("peer saved");
        storage
            .save_message(&Message {
                id: "delete-message".to_string(),
                conversation_id: peer.device_id.clone(),
                sender_device_id: peer.device_id.clone(),
                content: "稍后再聊".to_string(),
                message_type: MessageType::Text,
                file_meta: None,
                status: MessageStatus::Delivered,
                simulation: None,
                created_at: 11,
            })
            .expect("message saved");

        assert!(storage
            .delete_direct_conversation(&peer.device_id)
            .expect("direct deleted"));
        assert!(!storage
            .list_conversations()
            .expect("conversations")
            .iter()
            .any(|item| item.id == peer.device_id));
        assert!(storage
            .list_messages(&peer.device_id)
            .expect("messages")
            .is_empty());
        assert!(storage
            .list_peers()
            .expect("peers")
            .iter()
            .any(|item| item.device_id == peer.device_id));
        assert!(!storage
            .delete_direct_conversation(&peer.device_id)
            .expect("idempotent delete"));
        assert!(storage
            .delete_direct_conversation(DEFAULT_GROUP_ID)
            .is_err());
    }

    #[test]
    fn reopening_storage_removes_legacy_presence_notices_only() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        {
            let storage = Storage::open(&db_path).expect("storage opens");
            for (id, content, message_type) in [
                ("online", "同事 上线了", MessageType::System),
                ("offline", "同事 下线了", MessageType::System),
                ("notice", "管理员 更新了群公告", MessageType::System),
                ("chat", "同事 上线了", MessageType::Text),
            ] {
                storage
                    .save_message(&Message {
                        id: id.to_string(),
                        conversation_id: DEFAULT_GROUP_ID.to_string(),
                        sender_device_id: "system".to_string(),
                        content: content.to_string(),
                        message_type,
                        file_meta: None,
                        status: MessageStatus::Delivered,
                        simulation: None,
                        created_at: 10,
                    })
                    .expect("message saved");
            }
        }

        let reopened = Storage::open(&db_path).expect("storage reopens");
        let messages = reopened.list_messages(DEFAULT_GROUP_ID).expect("messages");
        assert_eq!(2, messages.len());
        assert!(messages.iter().any(|message| message.id == "notice"));
        assert!(messages.iter().any(|message| message.id == "chat"));
    }

    #[test]
    fn leaderboard_records_persist_and_keep_the_best_values() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        {
            let storage = Storage::open(&db_path).expect("storage opens");
            storage
                .upsert_game_stats(&[GameStatsRecord {
                    id: "monopoly:player-1".to_string(),
                    game: "monopoly".to_string(),
                    device_id: "player-1".to_string(),
                    nickname: "玩家一".to_string(),
                    total_games: 4,
                    wins: 2,
                    updated_at: 20,
                }])
                .expect("game stats saved");
            storage
                .upsert_game_stats(&[GameStatsRecord {
                    id: "monopoly:player-1".to_string(),
                    game: "monopoly".to_string(),
                    device_id: "player-1".to_string(),
                    nickname: "旧数据".to_string(),
                    total_games: 3,
                    wins: 3,
                    updated_at: 30,
                }])
                .expect("older game stats ignored");
            storage
                .upsert_minesweeper_leaderboard(&[MinesweeperLeaderboardRecord {
                    id: "9x9-10:player-1".to_string(),
                    device_id: "player-1".to_string(),
                    nickname: "玩家一".to_string(),
                    difficulty_key: "9x9-10".to_string(),
                    difficulty_label: "9 x 9".to_string(),
                    width: 9,
                    height: 9,
                    mines: 10,
                    elapsed_ms: 12_000,
                    moves: 32,
                    finished_at: 20,
                }])
                .expect("minesweeper record saved");
        }
        let reopened = Storage::open(&db_path).expect("storage reopens");
        let game = reopened.list_game_stats().expect("game stats");
        assert_eq!(1, game.len());
        assert_eq!(4, game[0].total_games);
        assert_eq!("玩家一", game[0].nickname);
        let minesweeper = reopened
            .list_minesweeper_leaderboard()
            .expect("minesweeper");
        assert_eq!(1, minesweeper.len());
        assert_eq!(12_000, minesweeper[0].elapsed_ms);
    }

    #[test]
    fn private_channel_members_and_key_round_trip() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        let members = vec![
            ChannelMemberSeed {
                device_id: "owner-1".to_string(),
                nickname: "群主".to_string(),
                avatar: Some("O".to_string()),
            },
            ChannelMemberSeed {
                device_id: "peer-1".to_string(),
                nickname: "成员".to_string(),
                avatar: None,
            },
        ];

        storage
            .upsert_private_channel(
                "private-1",
                "午休私有频道",
                "owner-1",
                "群主",
                "test-key",
                1,
                &members,
                100,
            )
            .expect("private channel saved");

        let conversations = storage.list_conversations().expect("conversations");
        let conversation = conversations
            .iter()
            .find(|item| item.id == "private-1")
            .expect("conversation exists");
        let key = storage
            .private_channel_key("private-1")
            .expect("key")
            .expect("key exists");
        let listed_members = storage.list_channel_members("private-1").expect("members");

        assert_eq!("午休私有频道", conversation.title);
        assert!(conversation.is_private);
        assert_eq!(
            Some("owner-1".to_string()),
            conversation.owner_device_id.clone()
        );
        assert_eq!(("test-key".to_string(), 1), key);
        assert_eq!(2, listed_members.len());
        assert!(storage
            .is_private_channel_member("private-1", "peer-1")
            .expect("member"));
    }

    #[test]
    fn migrates_private_channel_membership_when_profile_id_changes_to_mac() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        storage
            .upsert_private_channel(
                "private-migration",
                "旧频道",
                "legacy-device-id",
                "我",
                "test-key",
                1,
                &[ChannelMemberSeed {
                    device_id: "legacy-device-id".to_string(),
                    nickname: "我".to_string(),
                    avatar: None,
                }],
                100,
            )
            .expect("private channel saved");

        storage
            .migrate_profile_device_identity("legacy-device-id", "aa-bb-cc-dd-ee-ff")
            .expect("profile identity migrated");

        assert!(storage
            .is_private_channel_member("private-migration", "AA:BB:CC:DD:EE:FF")
            .expect("current mac remains a channel member"));
        let members = storage
            .list_channel_members("private-migration")
            .expect("members listed");
        assert_eq!("aa:bb:cc:dd:ee:ff", members[0].device_id);
    }

    #[test]
    fn recognizes_legacy_mac_separator_variants_as_the_local_channel_member() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        let profile = storage.get_or_create_profile().expect("profile");
        let current_id = "aa:bb:cc:dd:ee:ff";
        {
            let conn = storage.conn.lock().expect("connection");
            conn.execute(
                "UPDATE profile SET device_id = ?1 WHERE id = 1",
                params![current_id],
            )
            .expect("profile device id updated");
        }
        storage
            .upsert_private_channel(
                "private-mac-separator",
                "格式兼容频道",
                current_id,
                &profile.nickname,
                "test-key",
                1,
                &[ChannelMemberSeed {
                    device_id: current_id.to_string(),
                    nickname: profile.nickname.clone(),
                    avatar: None,
                }],
                100,
            )
            .expect("private channel saved");
        {
            let conn = storage.conn.lock().expect("connection");
            conn.execute(
                "UPDATE channel_members SET device_id = 'aa-bb-cc-dd-ee-ff' WHERE channel_id = 'private-mac-separator'",
                [],
            )
            .expect("legacy member id updated");
        }

        assert!(storage
            .is_private_channel_member("private-mac-separator", current_id)
            .expect("separator variant is treated as the current member"));
        let member = storage
            .list_channel_members("private-mac-separator")
            .expect("members")
            .into_iter()
            .next()
            .expect("self member");
        assert!(member.online, "self must be rendered online");
    }

    #[test]
    fn repairs_legacy_private_channel_membership_by_matching_local_ip() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        storage
            .upsert_peer(&Peer {
                device_id: "uuid_legacy_local".to_string(),
                nickname: "旧本机".to_string(),
                note: None,
                avatar: None,
                address: "192.168.50.8".to_string(),
                port: 18145,
                online: false,
                last_seen_at: 1,
                client_kind: "full".to_string(),
                supports_chat: true,
                nickname_locked: false,
                build_version: "0.1.0".to_string(),
                build_timestamp: 0,
                platform_os: String::new(),
            })
            .expect("legacy peer saved");
        storage
            .upsert_private_channel(
                "private-ip-migration",
                "历史频道",
                "uuid_legacy_local",
                "旧本机",
                "test-key",
                1,
                &[ChannelMemberSeed {
                    device_id: "uuid_legacy_local".to_string(),
                    nickname: "旧本机".to_string(),
                    avatar: None,
                }],
                100,
            )
            .expect("private channel saved");
        let profile = Profile {
            device_id: "aa:bb:cc:dd:ee:ff".to_string(),
            nickname: "新本机".to_string(),
            listen_port: 18145,
            avatar: None,
            nickname_locked: false,
        };

        storage
            .repair_legacy_private_channel_memberships(&profile, "192.168.50.8")
            .expect("legacy membership repaired");

        assert!(storage
            .is_private_channel_member("private-ip-migration", &profile.device_id)
            .expect("current profile is a channel member"));
    }

    #[test]
    fn stores_device_note_and_orders_online_peers_before_offline_peers() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        for (index, (id, nickname, online, last_seen_at)) in [
            ("aa:bb:cc:dd:ee:03", "Gamma", true, 300),
            ("aa:bb:cc:dd:ee:01", "Zeta", false, 100),
            ("aa:bb:cc:dd:ee:02", "Beta", false, 900),
        ]
        .into_iter()
        .enumerate()
        {
            storage
                .upsert_peer(&Peer {
                    device_id: id.to_string(),
                    nickname: nickname.to_string(),
                    note: None,
                    avatar: None,
                    address: format!("192.168.1.{}", index + 2),
                    port: 18145 + index as u16,
                    online,
                    last_seen_at,
                    client_kind: "full".to_string(),
                    supports_chat: true,
                    nickname_locked: false,
                    build_version: "0.3.3".to_string(),
                    build_timestamp: 0,
                    platform_os: "windows".to_string(),
                })
                .expect("peer saved");
        }
        storage
            .update_peer_note("aa:bb:cc:dd:ee:01", "阿尔法")
            .expect("note saved");

        let first = storage.list_peers().expect("peers listed");
        assert_eq!(
            vec![
                "aa:bb:cc:dd:ee:03",
                "aa:bb:cc:dd:ee:01",
                "aa:bb:cc:dd:ee:02"
            ],
            first
                .iter()
                .map(|peer| peer.device_id.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!(Some("阿尔法".to_string()), first[1].note);

        let mut refreshed = first[2].clone();
        refreshed.online = false;
        refreshed.last_seen_at = 9_999;
        storage
            .upsert_peer(&refreshed)
            .expect("heartbeat refresh saved");
        let second = storage.list_peers().expect("peers listed again");
        assert_eq!(
            vec![
                "aa:bb:cc:dd:ee:03",
                "aa:bb:cc:dd:ee:01",
                "aa:bb:cc:dd:ee:02"
            ],
            second
                .iter()
                .map(|peer| peer.device_id.as_str())
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn marks_stale_peers_offline() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        storage
            .upsert_peer(&Peer {
                device_id: "peer-1".to_string(),
                nickname: "同事".to_string(),
                note: None,
                avatar: None,
                address: "192.168.1.11".to_string(),
                port: 18145,
                online: true,
                last_seen_at: 10,
                client_kind: "full".to_string(),
                supports_chat: true,
                nickname_locked: false,
                build_version: "0.3.0+10".to_string(),
                build_timestamp: 10,
                platform_os: "windows".to_string(),
            })
            .expect("peer");

        let offline = storage.mark_stale_peers_offline(20).expect("marked");
        let peer = storage.get_peer("peer-1").expect("peer").expect("exists");

        assert_eq!(vec!["peer-1".to_string()], offline);
        assert!(!peer.online);
    }

    #[test]
    fn unsupported_peer_is_listed_as_device_but_not_as_chat_conversation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");

        storage
            .upsert_peer(&Peer {
                device_id: "limited-1".to_string(),
                nickname: "受限设备".to_string(),
                note: None,
                avatar: None,
                address: "192.168.1.50".to_string(),
                port: 18145,
                online: true,
                last_seen_at: 10,
                client_kind: "unknown".to_string(),
                supports_chat: false,
                nickname_locked: false,
                build_version: "0.3.0+10".to_string(),
                build_timestamp: 10,
                platform_os: "windows".to_string(),
            })
            .expect("limited peer saved");

        let listed_peers = storage.list_peers().expect("peers");
        assert_eq!(1, listed_peers.len());
        assert_eq!("full", listed_peers[0].client_kind);
        assert!(!listed_peers[0].supports_chat);
        assert!(!storage
            .list_conversations()
            .expect("conversations")
            .iter()
            .any(|conversation| conversation.id == "limited-1"));
    }

    const LEGACY_FACE_MARKER: &str = "LEGACY_FACE_MARKER";

    /// 按提交 95f6543 的原始建表语句构造全部 18 张旧视觉表（含外键）并写入互相引用的样例数据
    fn seed_legacy_vision_tables(conn: &Connection) {
        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS face_people (
                person_id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                photo_url TEXT,
                photo_sha256 TEXT,
                expires_at INTEGER,
                enabled INTEGER NOT NULL DEFAULT 1,
                version INTEGER NOT NULL,
                issued_by_device_id TEXT NOT NULL,
                issued_by_nickname TEXT NOT NULL,
                issued_at INTEGER NOT NULL,
                deleted_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS face_person_samples (
                sample_id TEXT PRIMARY KEY,
                person_id TEXT NOT NULL,
                photo_url TEXT NOT NULL,
                photo_sha256 TEXT,
                embedding BLOB,
                embedding_model_version TEXT,
                body_embedding BLOB,
                body_embedding_model_version TEXT,
                created_at INTEGER NOT NULL,
                FOREIGN KEY(person_id) REFERENCES face_people(person_id)
            );
            CREATE TABLE IF NOT EXISTS face_monitor_policies (
                target_device_id TEXT PRIMARY KEY,
                min_confidence INTEGER NOT NULL,
                body_min_confidence INTEGER NOT NULL DEFAULT 0,
                sample_fps INTEGER NOT NULL DEFAULT 0,
                consecutive_hits INTEGER NOT NULL,
                cooldown_seconds INTEGER NOT NULL,
                face_cooldown_seconds INTEGER NOT NULL DEFAULT 0,
                body_cooldown_seconds INTEGER NOT NULL DEFAULT 0,
                settings_locked INTEGER NOT NULL DEFAULT 0,
                version INTEGER NOT NULL,
                issued_by_device_id TEXT NOT NULL,
                issued_by_nickname TEXT NOT NULL,
                issued_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS camera_face_alerts (
                alert_id TEXT PRIMARY KEY,
                source_device_id TEXT NOT NULL,
                source_nickname TEXT NOT NULL,
                source_address TEXT,
                person_id TEXT NOT NULL,
                person_name TEXT NOT NULL,
                confidence INTEGER NOT NULL,
                recognition_level TEXT NOT NULL DEFAULT 'confirmed',
                face_confidence INTEGER,
                body_confidence INTEGER,
                consecutive_hits INTEGER NOT NULL,
                policy_version INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS camera_face_alert_feedbacks (
                alert_id TEXT NOT NULL,
                responder_device_id TEXT NOT NULL,
                responder_nickname TEXT NOT NULL,
                result TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY(alert_id, responder_device_id)
            );
            CREATE INDEX IF NOT EXISTS idx_face_people_active
                ON face_people(enabled, expires_at, deleted_at);

            CREATE TABLE IF NOT EXISTS vision_schema_migrations (
                version INTEGER PRIMARY KEY,
                checksum TEXT NOT NULL,
                applied_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vision_people_v2 (
                person_id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                expires_at INTEGER,
                version INTEGER NOT NULL,
                issued_by_device_id TEXT NOT NULL,
                issued_by_nickname TEXT NOT NULL,
                issued_at INTEGER NOT NULL,
                deleted_at INTEGER,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS person_reference_images_v2 (
                id TEXT PRIMARY KEY,
                person_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                quality_score REAL,
                face_quality_score REAL,
                body_quality_score REAL,
                face_usage_enabled INTEGER NOT NULL DEFAULT 1,
                body_usage_enabled INTEGER NOT NULL DEFAULT 1,
                body_sample_kind TEXT,
                body_weight REAL NOT NULL DEFAULT 1.0,
                body_weight_decay_at INTEGER,
                body_expires_at INTEGER,
                detected_subject_count INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE(person_id, sha256),
                FOREIGN KEY(person_id) REFERENCES vision_people_v2(person_id)
            );
            CREATE TABLE IF NOT EXISTS vision_embedding_spaces (
                embedding_space_id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                profile_version TEXT NOT NULL,
                modality TEXT NOT NULL,
                semantics_json TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS person_embeddings_v2 (
                embedding_id TEXT PRIMARY KEY,
                person_id TEXT NOT NULL,
                reference_image_id TEXT,
                embedding_space_id TEXT NOT NULL,
                modality TEXT NOT NULL,
                feature_role TEXT NOT NULL DEFAULT 'reference',
                vector_blob BLOB NOT NULL,
                quality_score REAL,
                source_kind TEXT NOT NULL DEFAULT 'legacy',
                state TEXT NOT NULL DEFAULT 'ready',
                valid_until INTEGER,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                FOREIGN KEY(person_id) REFERENCES vision_people_v2(person_id),
                FOREIGN KEY(reference_image_id) REFERENCES person_reference_images_v2(id),
                FOREIGN KEY(embedding_space_id) REFERENCES vision_embedding_spaces(embedding_space_id)
            );
            CREATE TABLE IF NOT EXISTS vision_model_profiles (
                profile_id TEXT NOT NULL,
                profile_version TEXT NOT NULL,
                display_name TEXT NOT NULL,
                tier TEXT NOT NULL,
                manifest_json TEXT NOT NULL,
                source_kind TEXT NOT NULL,
                install_state TEXT NOT NULL,
                is_active INTEGER NOT NULL DEFAULT 0,
                is_last_known_good INTEGER NOT NULL DEFAULT 0,
                install_path TEXT,
                installed_at INTEGER,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY(profile_id, profile_version)
            );
            CREATE TABLE IF NOT EXISTS vision_background_jobs (
                job_id TEXT PRIMARY KEY,
                activation_id TEXT,
                revision INTEGER NOT NULL DEFAULT 0,
                job_kind TEXT NOT NULL,
                state TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                cursor_json TEXT,
                completed_items INTEGER NOT NULL DEFAULT 0,
                total_items INTEGER NOT NULL DEFAULT 0,
                error_code TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vision_profile_activations (
                activation_id TEXT PRIMARY KEY,
                revision INTEGER NOT NULL DEFAULT 0,
                to_profile_id TEXT NOT NULL,
                to_profile_version TEXT NOT NULL,
                state TEXT NOT NULL,
                embedding_job_id TEXT,
                progress INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vision_runtime_state (
                singleton_id INTEGER PRIMARY KEY CHECK(singleton_id = 1),
                revision INTEGER NOT NULL,
                active_profile_id TEXT,
                active_profile_version TEXT,
                lifecycle TEXT NOT NULL,
                sampling_state TEXT NOT NULL,
                performance_state TEXT NOT NULL,
                user_paused INTEGER NOT NULL DEFAULT 0,
                consecutive_failure_count INTEGER NOT NULL DEFAULT 0,
                last_error_code TEXT,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vision_remote_command_state (
                issuer_device_id TEXT NOT NULL,
                target_device_id TEXT NOT NULL,
                highest_revision INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY(issuer_device_id, target_device_id)
            );
            CREATE TABLE IF NOT EXISTS vision_remote_command_nonces (
                nonce TEXT PRIMARY KEY,
                command_id TEXT NOT NULL,
                issuer_device_id TEXT NOT NULL,
                target_device_id TEXT NOT NULL,
                expires_at INTEGER NOT NULL,
                result_json TEXT NOT NULL,
                processed_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vision_alert_events (
                alert_id TEXT PRIMARY KEY,
                source_kind TEXT NOT NULL,
                source_device_id TEXT NOT NULL,
                source_nickname TEXT NOT NULL,
                source_address TEXT,
                person_id TEXT,
                person_name_snapshot TEXT,
                decision TEXT NOT NULL,
                match_score INTEGER NOT NULL,
                face_score INTEGER,
                body_score INTEGER,
                consecutive_hits INTEGER NOT NULL DEFAULT 1,
                policy_version INTEGER NOT NULL DEFAULT 0,
                legacy_source_alert_id TEXT UNIQUE,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vision_alert_feedbacks (
                alert_id TEXT NOT NULL,
                responder_device_id TEXT NOT NULL,
                responder_nickname TEXT NOT NULL,
                result TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY(alert_id, responder_device_id),
                FOREIGN KEY(alert_id) REFERENCES vision_alert_events(alert_id)
            );
            CREATE UNIQUE INDEX IF NOT EXISTS uq_vision_remote_command_target
                ON vision_remote_command_nonces(issuer_device_id, target_device_id, command_id);
            CREATE INDEX IF NOT EXISTS idx_vision_remote_nonce_expiry
                ON vision_remote_command_nonces(expires_at);
            CREATE INDEX IF NOT EXISTS idx_vision_reference_images_person
                ON person_reference_images_v2(person_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_vision_embeddings_person_space
                ON person_embeddings_v2(person_id, embedding_space_id, modality);
            CREATE INDEX IF NOT EXISTS idx_vision_alert_events_created
                ON vision_alert_events(created_at DESC);
            ",
        )
        .expect("create legacy vision tables");

        // 写入带外键关联的样例记录（覆盖旧版 face_* 与 v2 vision_* 全部表）
        conn.execute(
            "INSERT OR REPLACE INTO face_people
                (person_id, display_name, photo_url, photo_sha256, enabled, version, issued_by_device_id, issued_by_nickname, issued_at)
             VALUES ('p1', ?1, 'C:/user-photos/origin.jpg', 'sha-face-1', 1, 1, 'admin', '管理员', 100)",
            params![LEGACY_FACE_MARKER],
        )
        .expect("seed face_people");
        conn.execute(
            "INSERT OR REPLACE INTO face_person_samples
                (sample_id, person_id, photo_url, photo_sha256, embedding, embedding_model_version, created_at)
             VALUES ('s1', 'p1', 'C:/user-photos/origin.jpg', 'sha-face-1', X'01020304', 'v1', 100)",
            [],
        )
        .expect("seed face_person_samples");
        conn.execute(
            "INSERT OR REPLACE INTO face_monitor_policies
                (target_device_id, min_confidence, consecutive_hits, cooldown_seconds, version, issued_by_device_id, issued_by_nickname, issued_at)
             VALUES ('dev-1', 75, 2, 15, 1, 'admin', '管理员', 100)",
            [],
        )
        .expect("seed face_monitor_policies");
        conn.execute(
            "INSERT OR REPLACE INTO camera_face_alerts
                (alert_id, source_device_id, source_nickname, person_id, person_name, confidence, consecutive_hits, policy_version, created_at)
             VALUES ('a1', 'dev-1', '同事', 'p1', ?1, 90, 2, 1, 100)",
            params![LEGACY_FACE_MARKER],
        )
        .expect("seed camera_face_alerts");
        conn.execute(
            "INSERT OR REPLACE INTO camera_face_alert_feedbacks
                (alert_id, responder_device_id, responder_nickname, result, created_at)
             VALUES ('a1', 'dev-2', '同事二', 'real', 101)",
            [],
        )
        .expect("seed camera_face_alert_feedbacks");

        conn.execute(
            "INSERT OR REPLACE INTO vision_schema_migrations (version, checksum, applied_at)
             VALUES (5, 'vision-v5-initial', 100)",
            [],
        )
        .expect("seed vision_schema_migrations");
        conn.execute(
            "INSERT OR REPLACE INTO vision_people_v2
                (person_id, display_name, enabled, version, issued_by_device_id, issued_by_nickname, issued_at, created_at, updated_at)
             VALUES ('p1', ?1, 1, 1, 'admin', '管理员', 100, 100, 100)",
            params![LEGACY_FACE_MARKER],
        )
        .expect("seed vision_people_v2");
        conn.execute(
            "INSERT OR REPLACE INTO person_reference_images_v2
                (id, person_id, file_path, sha256, created_at, updated_at)
             VALUES ('img1', 'p1', 'face-reference-library/p1.jpg', 'sha-v2-1', 100, 100)",
            [],
        )
        .expect("seed person_reference_images_v2");
        conn.execute(
            "INSERT OR REPLACE INTO vision_embedding_spaces
                (embedding_space_id, profile_id, profile_version, modality, semantics_json, created_at)
             VALUES ('space-1', 'prof-1', '1.0', 'face', '{}', 100)",
            [],
        )
        .expect("seed vision_embedding_spaces");
        conn.execute(
            "INSERT OR REPLACE INTO person_embeddings_v2
                (embedding_id, person_id, reference_image_id, embedding_space_id, modality, vector_blob, created_at, updated_at)
             VALUES ('emb-1', 'p1', 'img1', 'space-1', 'face', X'0A0B0C0D', 100, 100)",
            [],
        )
        .expect("seed person_embeddings_v2");
        conn.execute(
            "INSERT OR REPLACE INTO vision_model_profiles
                (profile_id, profile_version, display_name, tier, manifest_json, source_kind, install_state, updated_at)
             VALUES ('prof-1', '1.0', 'default', 'standard', '{}', 'builtin', 'installed', 100)",
            [],
        )
        .expect("seed vision_model_profiles");
        conn.execute(
            "INSERT OR REPLACE INTO vision_background_jobs
                (job_id, job_kind, state, payload_json, created_at, updated_at)
             VALUES ('job-1', 'reindex', 'done', '{}', 100, 100)",
            [],
        )
        .expect("seed vision_background_jobs");
        conn.execute(
            "INSERT OR REPLACE INTO vision_profile_activations
                (activation_id, to_profile_id, to_profile_version, state, created_at, updated_at)
             VALUES ('act-1', 'prof-1', '1.0', 'active', 100, 100)",
            [],
        )
        .expect("seed vision_profile_activations");
        conn.execute(
            "INSERT OR REPLACE INTO vision_runtime_state
                (singleton_id, revision, lifecycle, sampling_state, performance_state, updated_at)
             VALUES (1, 1, 'ready', 'idle', 'normal', 100)",
            [],
        )
        .expect("seed vision_runtime_state");
        conn.execute(
            "INSERT OR REPLACE INTO vision_remote_command_state
                (issuer_device_id, target_device_id, highest_revision, updated_at)
             VALUES ('admin', 'dev-1', 1, 100)",
            [],
        )
        .expect("seed vision_remote_command_state");
        conn.execute(
            "INSERT OR REPLACE INTO vision_remote_command_nonces
                (nonce, command_id, issuer_device_id, target_device_id, expires_at, result_json, processed_at)
             VALUES ('nonce-1', 'cmd-1', 'admin', 'dev-1', 999999, '{}', 100)",
            [],
        )
        .expect("seed vision_remote_command_nonces");
        conn.execute(
            "INSERT OR REPLACE INTO vision_alert_events
                (alert_id, source_kind, source_device_id, source_nickname, person_id, person_name_snapshot, decision, match_score, created_at)
             VALUES ('va-1', 'camera', 'dev-1', '同事', 'p1', ?1, 'confirmed', 92, 100)",
            params![LEGACY_FACE_MARKER],
        )
        .expect("seed vision_alert_events");
        conn.execute(
            "INSERT OR REPLACE INTO vision_alert_feedbacks
                (alert_id, responder_device_id, responder_nickname, result, created_at)
             VALUES ('va-1', 'dev-2', '同事二', 'real', 101)",
            [],
        )
        .expect("seed vision_alert_feedbacks");
    }

    fn count_legacy_vision_tables(conn: &Connection) -> i64 {
        let placeholders = (1..=LEGACY_VISION_TABLES.len())
            .map(|idx| format!("?{idx}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ({placeholders})"
        );
        conn.query_row(
            &sql,
            rusqlite::params_from_iter(LEGACY_VISION_TABLES.iter()),
            |row| row.get(0),
        )
        .expect("count legacy vision tables")
    }

    fn count_table_rows(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
            .expect("count table rows")
    }

    #[test]
    fn purge_legacy_vision_data_removes_tables_and_keeps_chat() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");

        storage
            .save_message(&Message {
                id: "msg-keep-1".to_string(),
                conversation_id: DEFAULT_GROUP_ID.to_string(),
                sender_device_id: "me".to_string(),
                content: "保留的聊天记录".to_string(),
                message_type: MessageType::Text,
                file_meta: None,
                status: MessageStatus::Sent,
                simulation: None,
                created_at: 100,
            })
            .expect("save message");
        storage
            .upsert_private_channel(
                "chan-keep-1",
                "保留私密频道",
                "me",
                "我",
                "secret-key",
                1,
                &[ChannelMemberSeed {
                    device_id: "me".to_string(),
                    nickname: "我".to_string(),
                    avatar: None,
                }],
                100,
            )
            .expect("save private channel");
        storage
            .upsert_game_stats(&[GameStatsRecord {
                id: "gomoku:me".to_string(),
                game: "gomoku".to_string(),
                device_id: "me".to_string(),
                nickname: "我".to_string(),
                total_games: 3,
                wins: 2,
                updated_at: 100,
            }])
            .expect("save game stats");
        storage
            .upsert_minesweeper_leaderboard(&[MinesweeperLeaderboardRecord {
                id: "9x9-10:me".to_string(),
                device_id: "me".to_string(),
                nickname: "我".to_string(),
                difficulty_key: "9x9-10".to_string(),
                difficulty_label: "初级".to_string(),
                width: 9,
                height: 9,
                mines: 10,
                elapsed_ms: 12_345,
                moves: 20,
                finished_at: 100,
            }])
            .expect("save minesweeper leaderboard");

        let before_counts = {
            let conn = storage.conn.lock().expect("lock conn");
            seed_legacy_vision_tables(&conn);
            assert_eq!(18, count_legacy_vision_tables(&conn));
            [
                ("messages", count_table_rows(&conn, "messages")),
                ("private_channels", count_table_rows(&conn, "private_channels")),
                ("channel_members", count_table_rows(&conn, "channel_members")),
                ("game_stats", count_table_rows(&conn, "game_stats")),
                (
                    "minesweeper_leaderboard",
                    count_table_rows(&conn, "minesweeper_leaderboard"),
                ),
            ]
        };

        let purged = storage
            .purge_legacy_vision_data()
            .expect("purge legacy vision data");
        assert!(purged);

        let conn = storage.conn.lock().expect("lock conn");
        assert_eq!(0, count_legacy_vision_tables(&conn));
        for (table, expected) in before_counts {
            assert!(expected > 0, "{table} should have non-zero seeded rows");
            assert_eq!(
                expected,
                count_table_rows(&conn, table),
                "{table} row count must remain unchanged after purge"
            );
        }
    }

    #[test]
    fn purge_legacy_vision_data_erases_bytes_from_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("lanchat.sqlite3");
        {
            // 先按旧版默认日志模式写入视觉表数据并落盘到主库文件
            let raw_conn = Connection::open(&db_path).expect("open raw db");
            seed_legacy_vision_tables(&raw_conn);
        }
        let before_bytes = std::fs::read(&db_path).expect("read db before purge");
        assert!(
            before_bytes
                .windows(LEGACY_FACE_MARKER.len())
                .any(|w| w == LEGACY_FACE_MARKER.as_bytes()),
            "marker must exist on disk before purge"
        );
        {
            let storage = Storage::open(&db_path).expect("storage opens");
            assert!(storage
                .purge_legacy_vision_data()
                .expect("purge legacy vision data"));
        }

        let after_bytes = std::fs::read(&db_path).expect("read db after purge");
        assert!(
            !after_bytes
                .windows(LEGACY_FACE_MARKER.len())
                .any(|w| w == LEGACY_FACE_MARKER.as_bytes()),
            "LEGACY_FACE_MARKER bytes must be erased from sqlite file after purge and VACUUM"
        );
    }

    #[test]
    fn purge_legacy_vision_data_erases_previously_deleted_bytes_via_vacuum() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("deleted-before-upgrade.sqlite3");
        // 先初始化正常业务表（模拟已使用中的 v0.7.2 数据库），避免升级打开时建表复写 freelist 页
        drop(Storage::open(&db_path).expect("init baseline db"));

        {
            // 模拟旧版在 secure_delete=OFF 下先插入跨页人员记录再删除：
            // 被删除的溢出页进入 SQLite freelist；后续开启 secure_delete=ON 执行 DROP TABLE 不会清零已在 freelist 中的旧页，必须靠 VACUUM 重写文件才能擦除
            let raw_conn = Connection::open(&db_path).expect("open raw db");
            raw_conn
                .execute_batch("PRAGMA journal_mode = DELETE; PRAGMA secure_delete = OFF;")
                .expect("configure legacy db mode");
            seed_legacy_vision_tables(&raw_conn);
            let big_marker = format!("{LEGACY_FACE_MARKER}_").repeat(800);
            for i in 0..8 {
                raw_conn
                    .execute(
                        "INSERT INTO face_people
                            (person_id, display_name, photo_url, photo_sha256, enabled, version, issued_by_device_id, issued_by_nickname, issued_at)
                         VALUES (?1, ?2, 'C:/user-photos/origin.jpg', 'sha-face-big', 1, 1, 'admin', '管理员', 100)",
                        params![format!("p-deleted-{i}"), big_marker],
                    )
                    .expect("insert multi-page legacy person");
            }
            raw_conn
                .execute_batch(
                    "
                    DELETE FROM camera_face_alert_feedbacks;
                    DELETE FROM camera_face_alerts;
                    DELETE FROM face_person_samples;
                    DELETE FROM face_people;
                    DELETE FROM vision_alert_feedbacks;
                    DELETE FROM vision_alert_events;
                    DELETE FROM person_embeddings_v2;
                    DELETE FROM person_reference_images_v2;
                    DELETE FROM vision_people_v2;
                    ",
                )
                .expect("delete seeded vision rows while secure_delete is OFF");
        }

        let before_bytes = std::fs::read(&db_path).expect("read db before purge");
        assert!(
            before_bytes
                .windows(LEGACY_FACE_MARKER.len())
                .any(|w| w == LEGACY_FACE_MARKER.as_bytes()),
            "deleted row bytes must still linger on disk before VACUUM"
        );

        {
            let storage = Storage::open(&db_path).expect("storage opens");
            assert!(storage
                .purge_legacy_vision_data()
                .expect("purge legacy vision data"));
        }

        let after_bytes = std::fs::read(&db_path).expect("read db after purge");
        assert!(
            !after_bytes
                .windows(LEGACY_FACE_MARKER.len())
                .any(|w| w == LEGACY_FACE_MARKER.as_bytes()),
            "previously deleted bytes must be erased by VACUUM"
        );
    }

    #[test]
    fn purge_legacy_vision_data_is_idempotent() {
        let temp = tempfile::tempdir().expect("tempdir");
        let existing_db = temp.path().join("existing.sqlite3");
        let storage = Storage::open(&existing_db).expect("storage opens");
        {
            let conn = storage.conn.lock().expect("lock conn");
            seed_legacy_vision_tables(&conn);
        }
        assert!(storage.purge_legacy_vision_data().expect("first purge"));
        assert!(!storage.purge_legacy_vision_data().expect("second purge"));

        let fresh_db = temp.path().join("fresh.sqlite3");
        let fresh_storage = Storage::open(&fresh_db).expect("fresh storage opens");
        assert!(!fresh_storage
            .purge_legacy_vision_data()
            .expect("fresh purge"));
    }

    #[test]
    fn reopening_wal_database_reverts_to_delete_journal_mode() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("wal-revert.sqlite3");
        {
            let storage = Storage::open(&db_path).expect("storage opens");
            storage
                .save_message(&Message {
                    id: "msg-before-wal".to_string(),
                    conversation_id: DEFAULT_GROUP_ID.to_string(),
                    sender_device_id: "me".to_string(),
                    content: "切 WAL 前的消息".to_string(),
                    message_type: MessageType::Text,
                    file_meta: None,
                    status: MessageStatus::Sent,
                    simulation: None,
                    created_at: 100,
                })
                .expect("save pre-wal message");
            // 模拟先前测试版把库切换成 WAL 并继续写入消息
            let conn = storage.conn.lock().expect("lock conn");
            let mode: String = conn
                .query_row("PRAGMA journal_mode = WAL;", [], |row| row.get(0))
                .expect("switch to wal");
            assert_eq!("wal", mode.to_ascii_lowercase());
            conn.execute(
                "INSERT INTO messages (id, conversation_id, sender_device_id, content, status, created_at)
                 VALUES ('msg-in-wal', ?1, 'me', 'WAL 中写入的消息', 'sent', 200)",
                params![DEFAULT_GROUP_ID],
            )
            .expect("insert wal message");
        }

        let reopened = Storage::open(&db_path).expect("reopen storage");
        {
            let conn = reopened.conn.lock().expect("lock reopened conn");
            let mode: String = conn
                .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
                .expect("read journal_mode");
            assert_eq!("delete", mode.to_ascii_lowercase());
        }
        let messages = reopened.list_messages(DEFAULT_GROUP_ID).expect("messages");
        assert_eq!(2, messages.len());
        assert_eq!("msg-before-wal", messages[0].id);
        assert_eq!("msg-in-wal", messages[1].id);
    }

    #[test]
    fn purge_legacy_vision_data_retries_pending_vacuum() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("pending-vacuum.sqlite3");
        {
            let raw_conn = Connection::open(&db_path).expect("open raw db");
            raw_conn
                .execute_batch("PRAGMA secure_delete = OFF;")
                .expect("disable secure_delete");
            seed_legacy_vision_tables(&raw_conn);
        }

        {
            let storage = Storage::open(&db_path).expect("storage opens");
            // 先完成删表并真实写入待压缩标记 73（释放主连接锁后再由外部连接占锁模拟 VACUUM 失败）
            {
                let conn = storage.conn.lock().expect("lock conn");
                assert!(drop_legacy_vision_tables_locked(&conn)
                    .expect("drop legacy tables sets marker 73"));
            }

            // 用另一条独立连接持有写锁，真实制造 VACUUM 失败
            let blocker = Connection::open(&db_path).expect("open blocker conn");
            blocker
                .execute_batch("BEGIN IMMEDIATE;")
                .expect("acquire write lock on blocker conn");

            let failed = storage.purge_legacy_vision_data();
            assert!(
                failed.is_err(),
                "VACUUM must fail when another connection holds write lock"
            );
            {
                let conn = storage.conn.lock().expect("lock conn");
                let version_after_fail: i32 = conn
                    .query_row("PRAGMA user_version;", [], |row| row.get(0))
                    .expect("read user_version after failed vacuum");
                assert_eq!(73, version_after_fail);
            }

            // 释放占锁连接后重试，VACUUM 应成功并将 user_version 归零
            blocker
                .execute_batch("ROLLBACK;")
                .expect("release blocker lock");
            drop(blocker);

            assert!(storage
                .purge_legacy_vision_data()
                .expect("retry pending vacuum after lock released"));
            let conn = storage.conn.lock().expect("lock conn");
            let version_after_retry: i32 = conn
                .query_row("PRAGMA user_version;", [], |row| row.get(0))
                .expect("read user_version after retry");
            assert_eq!(0, version_after_retry);
        }

        let after_bytes = std::fs::read(&db_path).expect("read db after retry");
        assert!(
            !after_bytes
                .windows(LEGACY_FACE_MARKER.len())
                .any(|w| w == LEGACY_FACE_MARKER.as_bytes()),
            "marker bytes must be erased after pending VACUUM retries successfully"
        );
    }

    #[test]
    fn purge_legacy_vision_data_handles_tables_recreated_by_downgrade() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_path = temp.path().join("downgrade.sqlite3");
        let storage = Storage::open(&db_path).expect("storage opens");
        {
            let conn = storage.conn.lock().expect("lock conn");
            seed_legacy_vision_tables(&conn);
        }
        assert!(storage.purge_legacy_vision_data().expect("first purge"));

        // 模拟降级回 0.7.2 重新生成旧表，再升级回 0.7.3
        {
            let conn = storage.conn.lock().expect("lock conn");
            seed_legacy_vision_tables(&conn);
            assert_eq!(18, count_legacy_vision_tables(&conn));
        }
        assert!(storage
            .purge_legacy_vision_data()
            .expect("second purge after downgrade"));
        let conn = storage.conn.lock().expect("lock conn");
        assert_eq!(0, count_legacy_vision_tables(&conn));
    }
}
