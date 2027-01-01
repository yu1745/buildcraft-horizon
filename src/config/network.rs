//! 远端设置走服务端权限和校验，安装默认值与当前生效值分别传回。
use super::*;
use std::sync::OnceLock;

#[derive(PayloadCodec)]
struct Edit {
    index: u16,
    before: String,
    after: String,
}
#[derive(PayloadCodec)]
struct Request {
    session: i32,
    edits: Vec<Edit>,
}
#[derive(PayloadCodec)]
pub(super) struct Reply {
    pub session: i32,
    pub editable: bool,
    pub saved: Vec<String>,
    pub active: Vec<String>,
    pub overrides: Vec<String>,
    pub status: u8,
}

static UP: OnceLock<ToServer<Request>> = OnceLock::new();
static DOWN: OnceLock<ToClient<Reply>> = OnceLock::new();

pub(super) fn register(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut registrar = handlers.registrar("2").optional();
    let _ = UP.set(
        registrar.play_to_server_typed(PayloadId("buildcraft:config_request".into()), receive),
    );
    let _ = DOWN.set(registrar.play_to_client_typed(
        PayloadId("buildcraft:config_reply".into()),
        |r, _| {
            screen::server_reply(r);
            Ok(())
        },
    ));
}

pub(super) fn request(
    host: &mut dyn ClientHost,
    session: i32,
    changes: Option<(&Values, &Values)>,
) -> bool {
    let edits = changes.map_or_else(Vec::new, |(before, after)| {
        DEFS.iter()
            .enumerate()
            .filter(|(_, d)| !d.client() && before[d.key] != after[d.key])
            .map(|(index, d)| Edit {
                index: index as u16,
                before: before[d.key].clone(),
                after: after[d.key].clone(),
            })
            .collect()
    });
    UP.get()
        .is_some_and(|up| up.send(host, &Request { session, edits }).is_ok())
}

fn receive(request: Request, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    cx.enqueue_work(Arc::new(request))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}

impl PayloadWork for Request {
    fn run(&self, cx: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        let host = cx.server_host().map_err(|e| format!("{e:?}"))?;
        let owner = player.is_singleplayer_owner(host);
        let editable = owner || player.permission_level(host).is_some_and(|n| n >= 4);
        let overrides = ACTIVE_OVERRIDES.with_borrow(Clone::clone);
        let mut saved = server_file(host);
        let status = if self.edits.is_empty() {
            0
        } else if !editable {
            1
        } else if let Some(next) = checked_edits(
            &saved,
            &overrides,
            self.edits
                .iter()
                .map(|edit| (edit.index, edit.before.as_str(), edit.after.as_str())),
        ) {
            if write(host, FILE, &serialize(&next, false)).is_ok() {
                saved = next;
                2
            } else {
                3
            }
        } else {
            3
        };
        let reply = Reply {
            session: self.session,
            editable,
            saved: payload_parts(&serialize(&saved, false)),
            active: payload_parts(&serialize(&snapshot(), false)),
            overrides: payload_parts(&overrides.keys().copied().collect::<Vec<_>>().join("\n")),
            status,
        };
        DOWN.get()
            .ok_or("BuildCraft config reply is unavailable")?
            .reply(cx, &reply)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }
}
