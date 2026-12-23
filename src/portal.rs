//! デスクトップの窓口（xdg-desktop-portal）に、OS の機能を頼む。
//!
//! どれも返事を待つので、画面とは別のスレッドで呼ぶこと。

use std::collections::HashMap;
use std::pin::Pin;
use std::time::Duration;

use futures_core::Stream;
use zbus::{Connection, DynamicType, OwnedVariant, Variant, connection};

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// 頼みごとに添える、名前つきの値。
pub type Options = HashMap<&'static str, Variant<'static>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// 使う人がやめた。
    Canceled,
    /// この環境には、その機能が無い。
    Unsupported,
    Failed(String),
}

impl From<zbus::Error> for Failure {
    fn from(e: zbus::Error) -> Self {
        match &e {
            zbus::Error::MethodError(name, ..)
                if name.ends_with(".UnknownMethod")
                    || name.ends_with(".UnknownInterface")
                    || name.ends_with(".ServiceUnknown") =>
            {
                Self::Unsupported
            }
            _ => Self::Failed(e.to_string()),
        }
    }
}

/// 窓口の画面の親にするウィンドウの書き方。`owner` は `files::owner_window` の値。
pub fn parent_window(owner: isize) -> String {
    match owner {
        0 => String::new(),
        id => format!("x11:{id:x}"),
    }
}

async fn connect() -> zbus::Result<Connection> {
    connection::Builder::session()
        .method_timeout(Duration::from_secs(20))
        .build()
        .await
}

/// 窓口に、その機能（`org.freedesktop.portal.` の後の名前）があるか。
pub fn has(interface: &str) -> bool {
    let interface = format!("org.freedesktop.portal.{interface}");
    let version = zbus::block_on(async {
        let reply = connect()
            .await?
            .call_method(
                Some(DESTINATION),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(interface, "version"),
            )
            .await?;
        reply.body().deserialize::<OwnedVariant>()
    });
    version.is_ok()
}

/// デスクトップが暗い見た目を望んでいるか。決まっていないか、尋ねられなければ None。
pub fn prefers_dark() -> Option<bool> {
    let answer = zbus::block_on(async {
        let reply = connect()
            .await?
            .call_method(
                Some(DESTINATION),
                PATH,
                Some("org.freedesktop.portal.Settings"),
                // 新しい ReadOne は、Linux Mint 21 の窓口に無い。
                "Read",
                &("org.freedesktop.appearance", "color-scheme"),
            )
            .await?;
        reply.body().deserialize::<OwnedVariant>()
    });
    color_scheme(&answer.ok()?.into())
}

/// 1 は暗い、2 は明るい、0 は決まっていない。Read の答えは、入れ物が二重になっている。
fn color_scheme(value: &Variant<'_>) -> Option<bool> {
    let inner = value.downcast_ref::<Variant<'_>>();
    let number = match &inner {
        Ok(inner) => inner.downcast_ref::<u32>(),
        Err(_) => value.downcast_ref::<u32>(),
    };
    match number.ok()? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// 窓口につないだもの。続けて頼むとき（印刷の準備と印刷）は、同じものを使う。
pub struct Portal(Connection);

impl Portal {
    pub fn open() -> Result<Self, Failure> {
        Ok(Self(zbus::block_on(connect())?))
    }

    /// 頼んで、終わるまで待つ。`body` は、添える値の入れ物から、渡す値を作る。
    pub fn request<B>(
        &self,
        interface: &str,
        method: &str,
        body: impl FnOnce(Options) -> B,
    ) -> Result<HashMap<String, OwnedVariant>, Failure>
    where
        B: serde::Serialize + DynamicType,
    {
        zbus::block_on(self.ask(interface, method, body))
    }

    async fn ask<B>(
        &self,
        interface: &str,
        method: &str,
        body: impl FnOnce(Options) -> B,
    ) -> Result<HashMap<String, OwnedVariant>, Failure>
    where
        B: serde::Serialize + DynamicType,
    {
        let failed = |text: &str| Failure::Failed(text.to_owned());
        let sender = self.0.unique_name().ok_or_else(|| failed("no name"))?;
        let sender = sender.trim_start_matches(':').replace('.', "_");
        // 返事を聞き逃さないよう、頼む前から待つ。場所は、印（トークン）から決まる。
        let token = crate::app_info::APP_ID;
        let place = format!("{PATH}/request/{sender}/{token}");
        let interface = format!("org.freedesktop.portal.{interface}");
        let request = zbus::Proxy::new(
            &self.0,
            DESTINATION,
            place,
            "org.freedesktop.portal.Request",
        )
        .await?;
        let mut replies = request.receive_signal("Response").await?;

        let options = Options::from([("handle_token", Variant::from(token))]);
        self.0
            .call_method(
                Some(DESTINATION),
                PATH,
                Some(interface.as_str()),
                method,
                &body(options),
            )
            .await?;
        let reply = std::future::poll_fn(|cx| Pin::new(&mut replies).poll_next(cx)).await;
        let reply = reply.ok_or_else(|| failed("disconnected"))?;
        let (code, results): (u32, HashMap<String, OwnedVariant>) = reply.body().deserialize()?;
        match code {
            0 => Ok(results),
            1 => Err(Failure::Canceled),
            _ => Err(failed("the desktop refused the request")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_window_is_written_in_hex() {
        assert_eq!(parent_window(0), "");
        assert_eq!(parent_window(0x3a0_0007), "x11:3a00007");
    }
}
