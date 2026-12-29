//! Only http-server can establish a viewer. Never inherit a session through
//! an indirect application request. Panel fields are projected for that user.
#[psibase::service(name = "civility+1", query = "Query")]
#[allow(non_snake_case)]
mod service {
    use civility_trust::Query;
    use psibase::{services::http_server, *};
    #[action]
    fn serveSys(
        request: HttpRequest,
        socket: Option<i32>,
        user: Option<AccountNumber>,
    ) -> Option<HttpReply> {
        assert_eq!(
            get_sender(),
            http_server::SERVICE,
            "Only http-server may serve Civility"
        );
        let _ = socket;
        let root = http_server::Wrapper::call().rootHost(request.host.clone());
        let direct = !request.headers.iter().any(|h| h.matches("X-Psibase-Via"))
            && request
                .host
                .eq_ignore_ascii_case(&format!("civility.{}", root.to_string_lossy()));
        let viewer = user
            .filter(|a| direct && a.value != 0)
            .and_then(civility::principal)
            .unwrap_or_default();
        let db = civility::Db::new(KvMode::Read);
        serve_pql(
            &request,
            &Query {
                db: &db,
                user: &viewer,
            },
        )
        .or_else(|| psibase::serve_site(&request, "site"))
    }
}
