#[test]
fn auditoria_herencia_overwrites_y_administrator() {
    use crate::state::{Channel, Member, Overwrite, Role};
    let role = |id: &str, bits: u64| Role {
        id: id.into(),
        name: id.into(),
        color: 0,
        position: 0,
        permissions: bits.to_string(),
        permissions_bitfield: Some(bits.to_string()),
        member_count: 0,
        mentionable: false,
        hoist: false,
    };
    let mut roles = vec![role("guild", 1 << 10), role("role", 1 << 11)];
    let member = Member {
        user_id: "member".into(),
        username: "member".into(),
        nickname: None,
        roles: vec!["role".into()],
        bot: false,
        joined_at: None,
        avatar: None,
        flags: None,
    };
    let overwrite = |id: &str, type_, allow: u64, deny: u64| Overwrite {
        id: id.into(),
        type_,
        allow: allow.to_string(),
        deny: deny.to_string(),
    };
    let mut channel = Channel {
        id: "channel".into(),
        name: "channel".into(),
        channel_type: 0,
        parent_id: Some("category".into()),
        position: 0,
        overwrites: Some(vec![]),
        permissions_bitfield: None,
        topic: None,
    };
    let calculate = |roles: &[Role], channel: &Channel| {
        audit_channel_permissions("guild", Some("owner"), &member, roles, channel)
    };
    assert_eq!(
        calculate(&roles, &channel) & ((1 << 10) | (1 << 11)),
        (1 << 10) | (1 << 11)
    );
    channel.overwrites = Some(vec![
        overwrite("guild", 0, 0, 1 << 10),
        overwrite("role", 0, (1 << 10) | (1 << 13), 1 << 11),
        overwrite("member", 1, 1 << 11, 1 << 13),
    ]);
    let bits = calculate(&roles, &channel);
    assert_ne!(bits & (1 << 10), 0);
    assert_ne!(bits & (1 << 11), 0);
    assert_eq!(bits & (1 << 13), 0);
    roles[1] = role("role", 1 << 3);
    assert_ne!(calculate(&roles, &channel) & (1 << 13), 0);
}

#[tokio::test]
async fn informe_permisos_es_parcial_y_solo_lee() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    prohibir_cambios(&server).await;
    let inicio = server.received_requests().await.unwrap().len();
    let informe = v(mcp.informe_permisos_json(None).await.unwrap());
    assert_eq!(informe["status"], "partial");
    assert!(informe["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["permission"] == "ManageMessages"));
    assert!(informe["channel_overwrites"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["allow"] == "1024"));
    assert!(informe["limits"]
        .to_string()
        .contains("does not establish security"));
    assert!(informe["correction_workflow"]
        .as_str()
        .unwrap()
        .contains("Apply"));
    assert!(HERRAMIENTAS_LECTURA.contains(&"informe_permisos"));
    assert!(validar_accion("informe_permisos", &json!({})).is_err());
    let requests = server.received_requests().await.unwrap();
    assert!(requests[inicio..]
        .iter()
        .all(|r| r.method.as_str() == "GET"));
    assert_eq!(mcp.state.get_active_guild().as_deref(), Some("555"));
}

#[tokio::test]
async fn correccion_de_rol_sale_del_motor_sin_tocar_discord() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    prohibir_cambios(&server).await;
    let informe = v(mcp.informe_permisos_json(None).await.unwrap());
    assert_eq!(informe["incomplete"], false, "{informe}");
    let hallazgo = informe["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["tipo"] == "role_grant" && f["role_id"] == "700")
        .unwrap()
        .clone();
    let c = mcp
        .preparar_correccion_json("555", &hallazgo)
        .await
        .unwrap();
    let accion = &c["propuesta"]["acciones"][0];
    assert_eq!(accion["herramienta"], "editar_rol");
    assert_eq!(accion["args"]["role_id"], "700");
    assert_eq!(accion["args"]["permisos"], "0");
    assert_eq!(c["antes"], json!(["ManageMessages"]));
    assert_eq!(c["despues"], json!([]));
    assert!(
        c["validacion"]["errores"].as_array().unwrap().is_empty(),
        "{c}"
    );
    // Preparar no escribe nada: la propuesta espera la aprobación.
    assert!(server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .all(|r| r.method.as_str() == "GET"));
    // Un hallazgo que ya no está (descartado o resuelto) no se prepara.
    let mut viejo = hallazgo.clone();
    viejo["permission_bit"] = json!(3);
    assert!(mcp
        .preparar_correccion_json("555", &viejo)
        .await
        .unwrap_err()
        .contains("no longer present"));
}

#[tokio::test]
async fn correccion_que_supera_la_jerarquia_del_bot_no_se_ofrece() {
    let (_d, mcp, server) = mcp_con_servidor(TODO, true).await;
    prohibir_cambios(&server).await;
    // «Alto» está por encima del rol del bot y concede ManageMessages.
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            rol("555", "@everyone", 0, 0),
            rol("600", "Bot", 5, TODO),
            rol("700", "Moderadores", 3, 0),
            rol("900", "Alto", 9, 8192)
        ])))
        .with_priority(1)
        .mount(&server)
        .await;
    let informe = v(mcp.informe_permisos_json(None).await.unwrap());
    let hallazgo = informe["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["tipo"] == "role_grant" && f["role_id"] == "900")
        .unwrap()
        .clone();
    let e = mcp
        .preparar_correccion_json("555", &hallazgo)
        .await
        .unwrap_err();
    assert!(e.contains("above the bot"), "{e}");
}

#[tokio::test]
async fn correccion_sin_gestionar_roles_no_se_ofrece() {
    let (_d, mcp, server) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    prohibir_cambios(&server).await;
    let hallazgo = json!({"tipo":"role_grant","role_id":"700","permission_bit":13});
    let informe = v(mcp.informe_permisos_json(None).await.unwrap());
    if informe["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["role_id"] == "700" && f["permission_bit"] == 13)
    {
        let e = mcp
            .preparar_correccion_json("555", &hallazgo)
            .await
            .unwrap_err();
        assert!(e.contains("Gestionar roles"), "{e}");
        assert!(server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET"));
    } else {
        panic!("fixture should report the Moderadores grant: {informe}");
    }
}

#[tokio::test]
async fn auditoria_compara_solo_expectativas_explicitas() {
    let (_dir, mcp, server) = mcp_con_servidor(TODO, true).await;
    prohibir_cambios(&server).await;
    let expectation = |member: &str| ExpectativaPrivacidad {
        channel_id: "11".into(),
        member_id: member.into(),
        can_view: false,
        source: FuenteExpectativa::Plan,
        evidence: "Plan: restricted access".into(),
    };
    let fulfilled = v(mcp
        .informe_permisos_con_expectativas_json(None, &[expectation("1002")])
        .await
        .unwrap());
    assert!(!fulfilled["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["tipo"] == "privacy_discrepancy"));
    let violated = v(mcp
        .informe_permisos_con_expectativas_json(None, &[expectation("1001")])
        .await
        .unwrap());
    let findings = violated["findings"].as_array().unwrap();
    let finding = findings
        .iter()
        .find(|f| f["tipo"] == "privacy_discrepancy")
        .unwrap();
    assert_eq!(finding["channel_id"], "11");
    assert_eq!(finding["member_id"], "1001");
    assert_eq!(finding["expectation_source"], "plan");
    assert_eq!(finding["expectation_evidence"], "Plan: restricted access");
    assert_eq!(finding["actual_can_view"], true);
    assert_eq!(finding["expected_can_view"], false);
    assert!(finding["permissions_bits"].as_str().is_some());
    assert!(chrono::DateTime::parse_from_rfc3339(finding["checked_at"].as_str().unwrap()).is_ok());
    assert!(findings
        .iter()
        .all(|f| f["checked_at"] == violated["checked_at"]));
    Mock::given(method("GET")).and(path("/api/v10/guilds/555/channels"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{"id":"11","type":0,"name":"private","position":0,"permission_overwrites":[{"id":"700","type":0,"allow":"1024","deny":"0"}]}])))
            .with_priority(1).mount(&server).await;
    let no_expectation = v(mcp.informe_permisos_json(None).await.unwrap());
    assert!(no_expectation["channel_access"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["member_id"] == "1001" && a["view"] == true));
    assert!(!no_expectation["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["tipo"] == "privacy_discrepancy"));
}

#[tokio::test]
async fn auditoria_lectura_parcial_no_inventa_accesos() {
    let (_dir, mcp, server) = mcp_con_servidor(TODO, true).await;
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/members"))
        .respond_with(ResponseTemplate::new(403))
        .with_priority(1)
        .mount(&server)
        .await;
    let report = v(mcp.informe_permisos_json(None).await.unwrap());
    assert_eq!(report["incomplete"], true);
    assert!(report["missing_data"].to_string().contains("members"));
    assert!(report["channel_access"].as_array().unwrap().is_empty());
    assert!(report["bot_missing_build_permissions"].is_null());
}

#[tokio::test]
async fn auditoria_resalta_permisos_sensibles_del_overwrite() {
    let (_dir, mcp, server) = mcp_con_servidor(TODO, true).await;
    let bits = (1_u64 << 13) | (1 << 17) | (1 << 29);
    Mock::given(method("GET")).and(path("/api/v10/guilds/555/channels"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{"id":"10","type":0,"name":"test","position":0,"permission_overwrites":[{"id":"700","type":0,"allow":bits.to_string(),"deny":"0"}]}])))
            .with_priority(1).mount(&server).await;
    let report = v(mcp.informe_permisos_json(None).await.unwrap());
    for permission in ["ManageMessages", "MentionEveryone", "ManageWebhooks"] {
        assert!(report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["tipo"] == "channel_overwrite_grant" && f["permission"] == permission));
    }
}

// ------------------------- moderación, servidor, invitaciones y webhooks

const KICK: u64 = 1 << 1;
const BAN: u64 = 1 << 2;
const GESTIONAR_SERVIDOR: u64 = 1 << 5;
const CREAR_INVITACION: u64 = 1;
const GESTIONAR_APODOS: u64 = 1 << 27;
const GESTIONAR_WEBHOOKS: u64 = 1 << 29;
const MODERAR: u64 = 1 << 40;
const DUENO: &str = "That cannot be done to the server owner";
const JERARQUIA_MIEMBRO: &str = "That member has a role equal to or above the bot's: move the bot's role up in Server settings → Roles";

fn expulsar_a(user: &str) -> ExpulsarParams {
    ExpulsarParams {
        guild_id: None,
        user_id: user.into(),
        motivo: None,
    }
}

fn banear_a(user: &str, dias: Option<u32>) -> BanearParams {
    BanearParams {
        guild_id: None,
        user_id: user.into(),
        motivo: None,
        dias_mensajes: dias,
    }
}

fn silenciar_a(user: &str, minutos: u32) -> SilenciarParams {
    SilenciarParams {
        guild_id: None,
        user_id: user.into(),
        minutos,
        motivo: None,
    }
}

fn apodo_de(user: &str, apodo: Option<&str>) -> CambiarApodoParams {
    CambiarApodoParams {
        guild_id: None,
        user_id: user.into(),
        apodo: apodo.map(Into::into),
        motivo: None,
    }
}

fn servidor_vacio() -> EditarServidorParams {
    EditarServidorParams {
        guild_id: None,
        nombre: None,
        descripcion: None,
        nivel_verificacion: None,
        filtro_contenido_explicito: None,
        notificaciones_por_defecto: None,
        canal_del_sistema_id: None,
        canal_afk_id: None,
        afk_segundos: None,
    }
}

#[tokio::test]
async fn modera_con_el_motivo_en_la_auditoria() {
    let (_d, mcp, s) = mcp_con_servidor(KICK | BAN | MODERAR | GESTIONAR_APODOS, true).await;
    Mock::given(method("DELETE"))
        .and(path("/api/v10/guilds/555/members/1001"))
        .and(header("x-audit-log-reason", "spam"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/guilds/555/bans/1001"))
        .and(header("x-audit-log-reason", "insultos"))
        .and(wiremock::matchers::body_partial_json(
            json!({"delete_message_seconds": 2 * 86400}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v10/guilds/555/bans/1004"))
        .and(header("x-audit-log-reason", "perdonado"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    let ana = miembro("1001", "ana", Some("Anita"), &["700"]);
    Mock::given(method("PATCH"))
        .and(path("/api/v10/guilds/555/members/1001"))
        .and(header("x-audit-log-reason", "calma"))
        .and(wiremock::matchers::body_partial_json(
            json!({"communication_disabled_until": null}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(ana.clone()))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/api/v10/guilds/555/members/1001"))
        .and(header("x-audit-log-reason", "normas"))
        .and(wiremock::matchers::body_partial_json(
            json!({"nick": "Nuevo"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(ana))
        .expect(1)
        .mount(&s)
        .await;

    let mut p = expulsar_a("1001");
    p.motivo = Some("spam".into());
    assert!(mcp.expulsar_json(&p).await.unwrap().contains("kicked"));
    let mut p = banear_a("1001", Some(2));
    p.motivo = Some("insultos".into());
    assert!(mcp.banear_json(&p).await.unwrap().contains("banned"));
    let r = mcp
        .desbanear_json(None, "1004", Some("perdonado"))
        .await
        .unwrap();
    assert!(r.contains("Ban of 1004 removed"));
    let mut p = silenciar_a("1001", 0);
    p.motivo = Some("calma".into());
    assert!(mcp.silenciar_json(&p).await.unwrap().contains("removed"));
    let mut p = apodo_de("1001", Some("Nuevo"));
    p.motivo = Some("normas".into());
    assert!(mcp
        .cambiar_apodo_json(&p)
        .await
        .unwrap()
        .contains("Nickname"));
}

#[tokio::test]
async fn silencia_con_duracion() {
    let (_d, mcp, s) = mcp_con_servidor(MODERAR, true).await;
    let ana = miembro("1001", "ana", Some("Anita"), &["700"]);
    aceptar(
        &s,
        "PATCH",
        "/api/v10/guilds/555/members/1001",
        200,
        Some(ana),
        1,
    )
    .await;
    let r = mcp.silenciar_json(&silenciar_a("1001", 10)).await.unwrap();
    assert!(r.contains("timed out for 10 minutes"), "{r}");
    let peticiones = s.received_requests().await.unwrap();
    let patch = peticiones
        .iter()
        .find(|r| r.method.as_str() == "PATCH")
        .unwrap();
    let cuerpo: serde_json::Value = serde_json::from_slice(&patch.body).unwrap();
    assert!(cuerpo["communication_disabled_until"].is_string());
    // Más de 28 días: error de la app, sin llamar a Discord.
    let e = mcp
        .silenciar_json(&silenciar_a("1001", 40321))
        .await
        .unwrap_err();
    assert!(e.contains("28 days"), "{e}");
}

#[tokio::test]
async fn moderacion_rechaza_dueno_y_jerarquia_con_el_mensaje_de_la_app() {
    let (_d, mcp, s) = mcp_con_servidor(KICK | BAN | MODERAR | GESTIONAR_APODOS, true).await;
    con_rol_alto(&s, KICK | BAN | MODERAR | GESTIONAR_APODOS).await;
    get_json(
        &s,
        "/api/v10/guilds/555/members/1002",
        miembro("1002", "beto", None, &["900"]),
    )
    .await;
    prohibir_cambios(&s).await;
    // El dueño es «9».
    assert_eq!(
        mcp.expulsar_json(&expulsar_a("9")).await.unwrap_err(),
        DUENO
    );
    assert_eq!(
        mcp.banear_json(&banear_a("9", None)).await.unwrap_err(),
        DUENO
    );
    assert_eq!(
        mcp.silenciar_json(&silenciar_a("9", 5)).await.unwrap_err(),
        DUENO
    );
    let e = mcp.cambiar_apodo_json(&apodo_de("9", Some("x"))).await;
    assert_eq!(e.unwrap_err(), DUENO);
    // «1002» tiene un rol por encima del bot.
    assert_eq!(
        mcp.expulsar_json(&expulsar_a("1002")).await.unwrap_err(),
        JERARQUIA_MIEMBRO
    );
    assert_eq!(
        mcp.banear_json(&banear_a("1002", None)).await.unwrap_err(),
        JERARQUIA_MIEMBRO
    );
    assert_eq!(
        mcp.silenciar_json(&silenciar_a("1002", 5))
            .await
            .unwrap_err(),
        JERARQUIA_MIEMBRO
    );
    let e = mcp.cambiar_apodo_json(&apodo_de("1002", Some("x"))).await;
    assert_eq!(e.unwrap_err(), JERARQUIA_MIEMBRO);
    // Días de mensajes fuera de 0–7.
    let e = mcp.banear_json(&banear_a("1001", Some(8))).await;
    assert_eq!(
        e.unwrap_err(),
        "The days of messages to delete must be between 0 and 7"
    );
    let e = mcp.banear_json(&banear_a("1001", Some(300))).await;
    assert!(e.unwrap_err().contains("between 0 and 7"));
}

#[tokio::test]
async fn moderacion_sin_permiso_no_llega_a_discord() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let falta = |p: &str| format!("The bot is missing the permission «{p}»");
    let e = mcp.expulsar_json(&expulsar_a("1001")).await;
    assert_eq!(e.unwrap_err(), falta("Expulsar miembros"));
    let e = mcp.banear_json(&banear_a("1001", None)).await;
    assert_eq!(e.unwrap_err(), falta("Banear miembros"));
    let e = mcp.desbanear_json(None, "1004", None).await;
    assert_eq!(e.unwrap_err(), falta("Banear miembros"));
    let e = mcp.silenciar_json(&silenciar_a("1001", 5)).await;
    assert_eq!(e.unwrap_err(), falta("Moderar miembros"));
    let e = mcp.cambiar_apodo_json(&apodo_de("1001", Some("x"))).await;
    assert_eq!(e.unwrap_err(), falta("Gestionar apodos"));
    let e = mcp.editar_servidor_json(&servidor_vacio()).await;
    assert_eq!(e.unwrap_err(), falta("Gestionar servidor"));
    let p = CrearInvitacionParams {
        guild_id: None,
        channel_id: "11".into(),
        caducidad_segundos: None,
        usos_maximos: None,
    };
    let e = mcp.crear_invitacion_json(&p).await;
    assert_eq!(e.unwrap_err(), falta("Crear invitaciones"));
    let e = mcp.borrar_invitacion_json(None, "abc123").await;
    assert_eq!(e.unwrap_err(), falta("Gestionar servidor"));
    let p = CrearWebhookParams {
        guild_id: None,
        channel_id: "11".into(),
        nombre: "Avisos".into(),
    };
    let e = mcp.crear_webhook_json(&p).await;
    assert_eq!(e.unwrap_err(), falta("Gestionar webhooks"));
    let e = mcp.borrar_webhook_json(None, "900").await;
    assert_eq!(e.unwrap_err(), falta("Gestionar webhooks"));
}

#[tokio::test]
async fn edita_el_servidor_cambiando_solo_los_campos_indicados() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_SERVIDOR, true).await;
    let guild = json!({
        "id": "555", "name": "Taller 2", "owner_id": "9", "description": null,
        "roles": [], "emojis": [], "features": [], "afk_timeout": 300,
        "afk_channel_id": null, "system_channel_id": "11",
        "default_message_notifications": 1, "explicit_content_filter": 2,
        "verification_level": 1, "mfa_level": 0, "nsfw_level": 0,
        "premium_tier": 0, "system_channel_flags": 0
    });
    Mock::given(method("PATCH"))
        .and(path("/api/v10/guilds/555"))
        .and(wiremock::matchers::body_partial_json(json!({
            "name": "Taller 2", "verification_level": 1, "afk_channel_id": null,
            "system_channel_id": "11", "explicit_content_filter": 2
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(guild))
        .expect(1)
        .mount(&s)
        .await;
    let mut p = servidor_vacio();
    p.nombre = Some("Taller 2".into());
    p.nivel_verificacion = Some(1);
    p.canal_afk_id = Some(String::new());
    let r = v(mcp.editar_servidor_json(&p).await.unwrap());
    assert_eq!(r["servidor"]["nombre"], "Taller 2");
    assert_eq!(r["servidor"]["nivel_verificacion"], 1);
    assert!(r["servidor"]["canal_afk_id"].is_null());
    // Validaciones de la app: sin llamar a Discord.
    let mut p = servidor_vacio();
    p.nivel_verificacion = Some(9);
    assert!(mcp.editar_servidor_json(&p).await.is_err());
    let mut p = servidor_vacio();
    p.nombre = Some("x".into());
    assert!(mcp.editar_servidor_json(&p).await.is_err());
}

#[tokio::test]
async fn crea_y_borra_invitaciones() {
    let (_d, mcp, s) = mcp_con_servidor(CREAR_INVITACION | GESTIONAR_SERVIDOR, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/11/invites"))
        .and(wiremock::matchers::body_partial_json(
            json!({"max_age": 3600, "max_uses": 5}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"code": "abc123", "uses": 0, "max_uses": 5, "max_age": 3600,
                       "channel": {"id": "11", "name": "general"}}),
        ))
        .expect(1)
        .mount(&s)
        .await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/invites/abc123",
        200,
        Some(json!({"code": "abc123"})),
        1,
    )
    .await;
    let p = CrearInvitacionParams {
        guild_id: None,
        channel_id: "11".into(),
        caducidad_segundos: Some(3600),
        usos_maximos: Some(5),
    };
    let r = v(mcp.crear_invitacion_json(&p).await.unwrap());
    assert_eq!(r["invitacion"]["code"], "abc123");
    assert_eq!(r["invitacion"]["url"], "https://discord.gg/abc123");
    let r = mcp.borrar_invitacion_json(None, "abc123").await.unwrap();
    assert!(r.contains("abc123"));
    // Más de 7 días: error de la app.
    let p = CrearInvitacionParams {
        caducidad_segundos: Some(604_801),
        ..p
    };
    let e = mcp.crear_invitacion_json(&p).await.unwrap_err();
    assert!(e.contains("7 days"), "{e}");
}

#[tokio::test]
async fn eventos_sin_permiso_no_llegan_a_discord_y_con_permiso_si() {
    let falta = "The bot is missing the permission «Crear/Gestionar eventos»";
    let crear = |inicio: &str| CrearEventoParams {
        guild_id: None,
        nombre: "Torneo".into(),
        descripcion: None,
        inicio: inicio.into(),
        fin: Some("2099-05-01T22:00:00+02:00".into()),
        lugar: Some("Plaza".into()),
        canal_id: None,
    };
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let e = mcp
        .crear_evento_json(&crear("2099-05-01T20:00:00+02:00"))
        .await;
    assert_eq!(e.unwrap_err(), falta);
    let e = mcp.cancelar_evento_json(None, "9").await;
    assert_eq!(e.unwrap_err(), falta);

    let (_d, mcp, s) = mcp_con_servidor(1 << 33, true).await;
    aceptar(
        &s,
        "DELETE",
        "/api/v10/guilds/555/scheduled-events/9",
        204,
        None,
        1,
    )
    .await;
    let r = mcp.cancelar_evento_json(None, "9").await.unwrap();
    assert!(r.contains('9'), "{r}");
    let e = mcp
        .crear_evento_json(&crear("2001-05-01T20:00:00+02:00"))
        .await;
    assert_eq!(e.unwrap_err(), "The event start must be in the future");
}

#[tokio::test]
async fn encuestas_sin_permiso_no_llegan_a_discord_y_con_permiso_si() {
    let params = CrearEncuestaParams {
        guild_id: None,
        channel_id: "30".into(),
        pregunta: "¿Pizza?".into(),
        respuestas: vec![
            RespuestaEncuestaParams {
                texto: "Sí".into(),
                emoji: Some("🍕".into()),
            },
            RespuestaEncuestaParams {
                texto: "No".into(),
                emoji: None,
            },
        ],
        duracion_horas: None,
        voto_multiple: None,
    };
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_MENSAJES, true).await;
    prohibir_cambios(&s).await;
    let e = mcp.crear_encuesta_json(&params).await;
    assert_eq!(
        e.unwrap_err(),
        "The bot is missing the permission «Crear encuestas»"
    );

    let (_d, mcp, s) = mcp_con_servidor(1 << 49, true).await;
    aceptar(
        &s,
        "POST",
        "/api/v10/channels/30/messages",
        200,
        Some(json!({"id": "88"})),
        1,
    )
    .await;
    let r = mcp.crear_encuesta_json(&params).await.unwrap();
    assert!(r.contains("88"), "{r}");
    let mut mala = params;
    mala.duracion_horas = Some(769);
    assert_eq!(
        mcp.crear_encuesta_json(&mala).await.unwrap_err(),
        "The poll duration must be between 1 and 768 hours"
    );
}

#[tokio::test]
async fn crea_y_borra_webhooks_y_solo_al_crear_da_la_url() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_WEBHOOKS, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/channels/11/webhooks"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Avisos"}),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": "901", "name": "Avisos", "channel_id": "11",
                       "token": WEBHOOK_TOKEN, "type": 1})),
        )
        .expect(1)
        .mount(&s)
        .await;
    aceptar(&s, "DELETE", "/api/v10/webhooks/900", 204, None, 1).await;
    let p = CrearWebhookParams {
        guild_id: None,
        channel_id: "11".into(),
        nombre: "Avisos".into(),
    };
    let r = v(mcp.crear_webhook_json(&p).await.unwrap());
    assert_eq!(r["webhook"]["id"], "901");
    assert_eq!(
        r["webhook"]["url"],
        format!("https://discord.com/api/webhooks/901/{WEBHOOK_TOKEN}")
    );
    let r = mcp.borrar_webhook_json(None, "900").await.unwrap();
    assert!(r.contains("900"));
    // Nombre vacío: error de la app.
    let vacio = CrearWebhookParams {
        nombre: "  ".into(),
        ..p
    };
    assert!(mcp.crear_webhook_json(&vacio).await.is_err());
    // El listado sigue sin token.
    let lista = mcp.listar_webhooks_json(None).await.unwrap();
    assert!(!lista.contains(WEBHOOK_TOKEN));
}

#[tokio::test]
async fn las_herramientas_de_moderacion_estan_registradas() {
    let tools = ArgusMcp::tool_router().list_all();
    let nombres: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    for n in [
        "expulsar",
        "banear",
        "desbanear",
        "silenciar",
        "cambiar_apodo",
        "editar_servidor",
        "crear_invitacion",
        "borrar_invitacion",
        "crear_webhook",
        "borrar_webhook",
    ] {
        assert!(nombres.contains(&n.to_string()), "falta {n}");
    }
    let banear = tools.iter().find(|t| t.name == "banear").unwrap();
    assert!(banear.input_schema["properties"]["dias_mensajes"].is_object());
    assert!(banear.input_schema["properties"]["motivo"].is_object());
    let silenciar = tools.iter().find(|t| t.name == "silenciar").unwrap();
    assert!(silenciar.input_schema["properties"]["minutos"].is_object());
}

#[tokio::test]
async fn ejecutar_accion_usa_la_logica_del_mcp() {
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_CANALES | GESTIONAR_ROLES, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Mods", "permissions": "9216"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(rol("1000", "Mods", 1, 9216)))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "avisos", "type": 0, "topic": "t"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"id": "20", "type": 0, "guild_id": "555", "name": "avisos", "position": 4}),
        ))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/channels/11/permissions/700"))
        .and(wiremock::matchers::body_partial_json(
            json!({"allow": "9216", "deny": "2048", "type": 0}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;

    let r = v(mcp
        .ejecutar_accion(
            "crear_rol",
            json!({"nombre": "Mods", "permisos": ["ManageMessages", "ViewChannel"]}),
        )
        .await
        .unwrap());
    assert_eq!(r["rol"]["id"], "1000");
    let r = v(mcp
        .ejecutar_accion("crear_canal", json!({"nombre": "avisos", "tema": "t"}))
        .await
        .unwrap());
    assert_eq!(r["canal"]["id"], "20");
    let r = mcp
        .ejecutar_accion(
            "permiso_canal",
            json!({"channel_id": "11", "target_id": "700", "tipo": "rol",
                       "permitir": ["ManageMessages", "ViewChannel"], "denegar": "2048"}),
        )
        .await
        .unwrap();
    assert!(r.contains("updated"));

    // Nombre inventado, herramienta de lectura y argumentos inválidos.
    let e = mcp.ejecutar_accion("inventada", json!({})).await;
    assert!(e.unwrap_err().contains("Unknown action"));
    let e = mcp.ejecutar_accion("listar_roles", json!({})).await;
    assert!(e.unwrap_err().contains("read-only"));
    let e = mcp.ejecutar_accion("crear_rol", json!({"color": 1})).await;
    assert!(e.unwrap_err().contains("Invalid arguments"));
}

#[tokio::test]
async fn ejecutar_propuesta_resuelve_nombres_a_ids() {
    // Como en la app: el MCP sin servidor activo; la app pone su guild_id.
    let (_d, mcp, s) = mcp_con_servidor(GESTIONAR_CANALES | GESTIONAR_ROLES, false).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "Nueva", "type": 4}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"id": "30", "type": 4, "guild_id": "555", "name": "Nueva", "position": 5}),
        ))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_partial_json(
            json!({"name": "avisos", "type": 0, "parent_id": "30"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"id": "31", "type": 0, "guild_id": "555", "name": "avisos", "position": 6,
                       "parent_id": "30"}),
        ))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/v10/channels/31/permissions/700"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;

    let acc = |h: &str, args: serde_json::Value| crate::propuesta::Accion {
        herramienta: h.to_string(),
        args,
        descripcion: h.to_string(),
    };
    // Desordenada: el permiso y el canal van antes que su categoría.
    let p = Propuesta {
        resumen: "x".to_string(),
        acciones: vec![
            acc(
                "permiso_canal",
                json!({"channel_id": "avisos", "target_id": "Moderadores", "tipo": "rol",
                           "permitir": "1024"}),
            ),
            acc("dar_rol", json!({"user_id": "1001", "role_id": "Fantasma"})),
            acc(
                "crear_canal",
                json!({"nombre": "avisos", "parent": "Nueva"}),
            ),
            acc(
                "crear_canal",
                json!({"nombre": "Nueva", "tipo": "categoria"}),
            ),
        ],
    };
    let p = crate::propuesta::con_servidor(&p, "555");
    let r = mcp.ejecutar_propuesta(&p).await.unwrap();
    let h: Vec<_> = r.iter().map(|x| x.herramienta.as_str()).collect();
    assert_eq!(
        h,
        ["crear_canal", "crear_canal", "permiso_canal", "dar_rol"]
    );
    assert_eq!(r[0].descripcion, "crear_canal");
    assert!(r[..3].iter().all(|x| x.estado == EstadoAccion::Ok), "{r:?}");
    // La referencia que no se resuelve se omite, sin tocar Discord.
    assert_eq!(r[3].estado, EstadoAccion::Omitida);
    assert!(r[3].mensaje.contains("«Fantasma»"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cambio_de_servidor_durante_propuesta_sin_guild_id() {
    let (_dir, mcp, discord) = mcp_con_servidor(GESTIONAR_CANALES, true).await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id":"31", "type":0, "guild_id":"555", "name":"test", "position":1
        })))
        .expect(2)
        .mount(&discord)
        .await;
    let propuesta = Propuesta {
        resumen: String::new(),
        acciones: vec![
            accion("crear_canal", json!({"nombre":"uno"})),
            accion("crear_canal", json!({"nombre":"dos"})),
        ],
    };
    let state = mcp.state.clone();
    let pool = mcp.pool.clone();
    let config = state.config.lock().unwrap().clone();
    let bot_original = config.active_bot_id.clone().unwrap();
    assert_eq!(config.active_guild_id.as_deref(), Some("555"));
    let mut cambiado = false;
    let resultado = mcp
        .ejecutar_propuesta_con(
            &propuesta,
            &AtomicBool::new(false),
            &mut |total, resultado| {
                if !cambiado {
                    assert_eq!(total, 2);
                    assert_eq!(resultado.indice, 0);
                    assert_eq!(resultado.estado, EstadoAccion::Ok);
                    cambiado = true;
                    assert_eq!(state.get_active_guild().as_deref(), Some("555"));
                    state.set_active_guild("556");
                    let state = state.clone();
                    let pool = pool.clone();
                    std::thread::spawn(move || {
                        tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .unwrap()
                            .block_on(state.save_config_to_pool(&pool))
                            .unwrap();
                    })
                    .join()
                    .unwrap();
                }
            },
        )
        .await
        .unwrap();
    assert!(cambiado);
    assert_eq!(state.get_active_guild().as_deref(), Some("556"));
    assert_eq!(resultado.hechas, 2);
    let writes: Vec<_> = discord
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| r.url.path().to_string())
        .collect();
    assert_eq!(writes, vec!["/api/v10/guilds/555/channels"; 2]);
    let history = crate::operaciones::listar(&mcp.pool, &bot_original, "555")
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].status, "unverified");
    assert!(history[0].steps.iter().all(|s| s.status == "unverified"));
    assert!(crate::operaciones::listar(&mcp.pool, &bot_original, "556")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn crear_canal_permisos_combina_categoria_y_rol_nuevo() {
    let (_d, mcp, s) = mcp_con_servidor(TODO, true).await;
    let creado = std::sync::Arc::new(AtomicBool::new(false));
    let para_roles = creado.clone();
    Mock::given(method("GET"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(move |_: &wiremock::Request| {
            let mut roles = vec![
                rol("555", "@everyone", 0, 0),
                rol("600", "Bot", 5, TODO),
                rol("700", "Moderadores", 3, 8192),
            ];
            if para_roles.load(Ordering::SeqCst) {
                roles.push(rol("1200", "Nuevo", 1, 0));
            }
            ResponseTemplate::new(200).set_body_json(roles)
        })
        .with_priority(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/roles"))
        .respond_with(move |_: &wiremock::Request| {
            creado.store(true, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(rol("1200", "Nuevo", 1, 0))
        })
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v10/channels/20"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "20", "type": 4, "guild_id": "555", "name": "Categoria",
            "permission_overwrites": [
                {"id": "555", "type": 0, "allow": "0", "deny": "1024"},
                {"id": "700", "type": 0, "allow": "1024", "deny": "0"}
            ]
        })))
        .with_priority(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v10/guilds/555/channels"))
        .and(wiremock::matchers::body_json(
            json!({"name": "privado", "type": 0, "parent_id": "20",
            "permission_overwrites": [
                {"id": "700", "type": 0, "allow": "1024", "deny": "0"},
                {"id": "555", "type": 0, "allow": "1024", "deny": "0"},
                {"id": "1200", "type": 0, "allow": "2048", "deny": "0"}
            ]}),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "id": "50", "type": 0, "guild_id": "555", "name": "privado", "parent_id": "20"
        })))
        .expect(1)
        .mount(&s)
        .await;
    let p = Propuesta {
        resumen: String::new(),
        acciones: vec![
            accion("crear_rol", json!({"nombre": "Nuevo"})),
            accion(
                "crear_canal",
                json!({"nombre": "privado", "categoria_id": "20", "permisos": [
                    {"objetivo": "@everyone", "tipo": "rol", "permitir": ["ViewChannel"]},
                    {"objetivo": "Nuevo", "tipo": "rol", "permitir": ["SendMessages"]}
                ]}),
            ),
        ],
    };
    assert!(crate::propuesta::validar_acciones(&p, &Nombres::default())
        .errores
        .is_empty());
    let r = mcp.ejecutar_propuesta(&p).await.unwrap();
    assert!(r.iter().all(|r| r.estado == EstadoAccion::Ok), "{r:?}");
}
