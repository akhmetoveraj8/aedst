//! `aedst.tasks.v1.TasksService` (Go's `features/core/transport/connect.go`). The caller always comes from
//! the verified identity, never from the request (no IDOR by construction). Procedures not yet ported
//! answer `unimplemented`; in the `hybrid` profile the ingress keeps them on the Go server.
//!
//! Go validates requests with protovalidate before the handler runs; Rust has no protovalidate, so the
//! `buf.validate` rules of each implemented procedure are checked here (same code, `invalid_argument`; the
//! message text may differ from protovalidate's).

use buffa::{HasMessageView, MessageField};
use connectrpc::{ConnectError, ErrorCode, RequestContext, Response, ServiceRequest, ServiceResult};
use uuid::Uuid;

use super::mapping;
use crate::modules::tasks::api::{self, ListParams};
use crate::platform::auth::Identity;
use crate::platform::httpserver::errors::to_connect_error;
use crate::proto::aedst::tasks::v1 as pb;
use crate::shared::ids;
use crate::shared::pagination::{Cursor, MAX_LIMIT};

const MAX_SEARCH_CHARS: usize = 200;
const MAX_PAGE_TOKEN_CHARS: usize = 512;

/// The handler over the tasks [`api::Service`].
pub struct Handler<S> {
    service: S,
}

impl<S: api::Service> Handler<S> {
    /// A handler over `service`.
    pub fn new(service: S) -> Self {
        Self { service }
    }
}

fn invalid(message: impl Into<String>) -> ConnectError {
    ConnectError::new(ErrorCode::InvalidArgument, format!("validation error: {}", message.into()))
}

fn not_yet(method: &str) -> ConnectError {
    ConnectError::new(
        ErrorCode::Unimplemented,
        format!("{method} is not implemented by the Rust backend yet (ADR-0027 parity table); route it to the Go server"),
    )
}

/// The verified caller (Go's `taskproto.RequireIdentity`). Unreachable without one: the access guard has
/// already refused the request; checked anyway rather than trusting the wiring.
fn require_identity(ctx: &RequestContext) -> Result<Uuid, ConnectError> {
    Identity::from_extensions(ctx.extensions())
        .map(|identity| identity.user_id)
        .ok_or_else(|| ConnectError::new(ErrorCode::Unauthenticated, "missing identity"))
}

fn parse_id(raw: &str) -> Result<Uuid, ConnectError> {
    ids::parse(raw).map_err(|_| invalid("id: value must be a valid UUID"))
}

/// The zero-copy view of `ListTasksRequest` the dispatcher decoded (no owned copy of the request is made).
type ListView<'a> = <pb::ListTasksRequest as HasMessageView>::View<'a>;

/// The `buf.validate` rules of `ListTasksRequest`, then the domain parameters. Reads the view in place: only
/// the search text and the page token are copied, because the parameters outlive the request buffer.
fn list_params(user_id: Uuid, req: &ListView<'_>) -> Result<(ListParams, String), ConnectError> {
    let statuses = req
        .statuses
        .iter()
        .map(|s| mapping::status_from_proto(*s).ok_or_else(|| invalid("statuses: value must be a defined, specified status")))
        .collect::<Result<Vec<_>, _>>()?;
    let priorities = req
        .priorities
        .iter()
        .map(|p| mapping::priority_from_proto(*p).ok_or_else(|| invalid("priorities: value must be a defined, specified priority")))
        .collect::<Result<Vec<_>, _>>()?;
    if req.search.chars().count() > MAX_SEARCH_CHARS {
        return Err(invalid("search: value length must be at most 200 characters"));
    }
    if !(0..=MAX_LIMIT).contains(&req.page_size) {
        return Err(invalid("page_size: value must be greater than or equal to 0 and less than or equal to 100"));
    }
    if req.page_token.chars().count() > MAX_PAGE_TOKEN_CHARS {
        return Err(invalid("page_token: value length must be at most 512 characters"));
    }
    let params = ListParams {
        user_id,
        statuses,
        priorities,
        search: req.search.to_owned(),
        sort_by: mapping::sort_by(req.sort_by),
        direction: mapping::direction(req.sort_direction),
        limit: req.page_size,
        after: None,
    }
    .with_clamped_limit();
    Ok((params, req.page_token.to_owned()))
}

fn count(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

impl<S: api::Service> pb::TasksService for Handler<S> {
    async fn create_task(
        &self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, pb::CreateTaskRequest>,
    ) -> ServiceResult<pb::CreateTaskResponse> {
        Err(not_yet("CreateTask"))
    }

    async fn get_task(
        &self,
        ctx: RequestContext,
        request: ServiceRequest<'_, pb::GetTaskRequest>,
    ) -> ServiceResult<pb::GetTaskResponse> {
        let user_id = require_identity(&ctx)?;
        let id = parse_id(request.id)?;
        let task = self
            .service
            .get_task(user_id, id)
            .await
            .map_err(|e| to_connect_error(&e))?;
        Response::ok(pb::GetTaskResponse {
            task: MessageField::some(mapping::task(&task)),
            ..Default::default()
        })
    }

    async fn list_tasks(
        &self,
        ctx: RequestContext,
        request: ServiceRequest<'_, pb::ListTasksRequest>,
    ) -> ServiceResult<pb::ListTasksResponse> {
        let user_id = require_identity(&ctx)?;
        let (mut params, page_token) = list_params(user_id, &request)?;
        // The cursor is bound to the effective ordering, so it is decoded after the defaults applied.
        params.after = Cursor::decode(&page_token, &params.sort_token())
            .map_err(|_| ConnectError::new(ErrorCode::InvalidArgument, "invalid page_token"))?;
        let result = self
            .service
            .list_tasks(params)
            .await
            .map_err(|e| to_connect_error(&e))?;
        Response::ok(pb::ListTasksResponse {
            tasks: result.tasks.iter().map(mapping::task).collect(),
            next_page_token: result.next.map(|c| c.encode()).unwrap_or_default(),
            total_count: count(result.total),
            ..Default::default()
        })
    }

    async fn update_task(
        &self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, pb::UpdateTaskRequest>,
    ) -> ServiceResult<pb::UpdateTaskResponse> {
        Err(not_yet("UpdateTask"))
    }

    async fn delete_task(
        &self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, pb::DeleteTaskRequest>,
    ) -> ServiceResult<pb::DeleteTaskResponse> {
        Err(not_yet("DeleteTask"))
    }

    async fn complete_task(
        &self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, pb::CompleteTaskRequest>,
    ) -> ServiceResult<pb::CompleteTaskResponse> {
        Err(not_yet("CompleteTask"))
    }

    async fn reopen_task(
        &self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, pb::ReopenTaskRequest>,
    ) -> ServiceResult<pb::ReopenTaskResponse> {
        Err(not_yet("ReopenTask"))
    }

    async fn get_task_stats(
        &self,
        ctx: RequestContext,
        _request: ServiceRequest<'_, pb::GetTaskStatsRequest>,
    ) -> ServiceResult<pb::GetTaskStatsResponse> {
        let user_id = require_identity(&ctx)?;
        let stats = self
            .service
            .get_stats(user_id)
            .await
            .map_err(|e| to_connect_error(&e))?;
        Response::ok(pb::GetTaskStatsResponse {
            total: count(stats.total),
            todo: count(stats.todo),
            in_progress: count(stats.in_progress),
            done: count(stats.done),
            overdue: count(stats.overdue),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buffa::EnumValue;

    fn request() -> pb::ListTasksRequest {
        pb::ListTasksRequest::default()
    }

    /// Validates `req` the way the handler does: encoded, then read through its view.
    fn list_params(user: Uuid, req: &pb::ListTasksRequest) -> Result<(ListParams, String), ConnectError> {
        let bytes = buffa::Message::encode_to_vec(req);
        let view = pb::ListTasksRequest::decode_view(&bytes).unwrap();
        super::list_params(user, &view)
    }

    #[test]
    fn list_validation_mirrors_buf_validate() {
        let user = Uuid::nil();
        let (params, _) = list_params(user, &request()).unwrap();
        assert_eq!(params.limit, 20);
        assert_eq!(params.sort_token(), "created_at:desc");

        let too_big = pb::ListTasksRequest { page_size: 101, ..request() };
        assert_eq!(list_params(user, &too_big).unwrap_err().code, ErrorCode::InvalidArgument);

        let unspecified = pb::ListTasksRequest { statuses: vec![EnumValue::from(0)], ..request() };
        assert_eq!(list_params(user, &unspecified).unwrap_err().code, ErrorCode::InvalidArgument);

        let long_search = pb::ListTasksRequest { search: "й".repeat(201), ..request() };
        assert!(list_params(user, &long_search).is_err());
        let ok_search = pb::ListTasksRequest { search: "й".repeat(200), ..request() };
        assert!(list_params(user, &ok_search).is_ok(), "max_len counts characters, not bytes");
    }

    #[test]
    fn ids_must_be_uuids() {
        assert!(parse_id("not-a-uuid").is_err());
        assert!(parse_id("0190f5c8-7a1b-7c3d-8e4f-1234567890ab").is_ok());
    }
}
