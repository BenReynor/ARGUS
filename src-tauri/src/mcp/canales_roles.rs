use super::*;

impl ArgusMcp {
    pub async fn crear_canal_json(&self, p: &CrearCanalParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let tipo = codigo_tipo_canal(p.tipo.as_deref())?;
        let mut overwrites = Vec::new();
        if let Some(permisos) = &p.permisos {
            let roles = commands::leer_roles(&self.state, &gid, self.url()).await?;
            let mut nombres = Nombres::desde(&roles, &[]);
            if permisos
                .iter()
                .any(|p| matches!(p.tipo, TipoObjetivoCanal::Miembro))
            {
                let miembros = commands::leer_miembros(&self.state, &gid, self.url()).await?;
                nombres.registrar_miembros(&miembros);
            }
            for p in permisos {
                let tipo = match p.tipo {
                    TipoObjetivoCanal::Rol => "rol",
                    TipoObjetivoCanal::Miembro => "miembro",
                };
                let id = if tipo == "rol" && p.objetivo.trim() == "@everyone" {
                    gid.clone()
                } else {
                    nombres.resolver_objetivo(&p.objetivo, tipo)?
                };
                overwrites.push(
                    serde_json::from_value(json!({
                        "id": id, "type": if tipo == "rol" { 0 } else { 1 },
                        "allow": crate::discord::bits_desde_nombres(&p.permitir)?,
                        "deny": crate::discord::bits_desde_nombres(&p.denegar)?
                    }))
                    .map_err(|e| format!("Invalid permission overwrite: {e}"))?,
                );
            }
        }
        let datos = DatosCanal {
            permission_overwrites: Some(overwrites),
            name: Some(p.nombre.clone()),
            channel_type: Some(tipo),
            parent_id: p.categoria_id.clone(),
            topic: p.tema.clone(),
            nsfw: p.nsfw,
            rate_limit_per_user: p.slowmode_segundos,
        };
        let canal = commands::crear_canal(&self.state, &gid, &datos, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "canal": canal_json(&canal) }).to_string())
    }

    pub async fn editar_canal_json(&self, p: &EditarCanalParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let datos = DatosCanal {
            permission_overwrites: None,
            name: p.nombre.clone(),
            channel_type: None,
            parent_id: p.categoria_id.clone(),
            topic: p.tema.clone(),
            nsfw: p.nsfw,
            rate_limit_per_user: p.slowmode_segundos,
        };
        let canal =
            commands::editar_canal(&self.state, &gid, p.channel_id.trim(), &datos, self.url())
                .await
                .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "canal": canal_json(&canal) }).to_string())
    }

    pub async fn borrar_canal_json(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::borrar_canal(&self.state, &gid, channel_id.trim(), self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn ordenar_canales_json(
        &self,
        guild_id: Option<&str>,
        posiciones: &[Posicion],
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let pares: Vec<(String, u64)> = posiciones
            .iter()
            .map(|p| (p.id.trim().to_string(), p.posicion))
            .collect();
        let texto = commands::reordenar_canales(&self.state, &gid, &pares, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn crear_rol_json(&self, p: &CrearRolParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let datos = DatosRol {
            name: Some(p.nombre.clone()),
            color: color_opcional(&p.color)?,
            hoist: p.separado,
            mentionable: p.mencionable,
            permissions: bits_opcionales(&p.permisos)?,
        };
        let rol = commands::crear_rol(&self.state, &gid, &datos, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "rol": rol_json(&rol) }).to_string())
    }

    pub async fn editar_rol_json(&self, p: &EditarRolParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let datos = DatosRol {
            name: p.nombre.clone(),
            color: color_opcional(&p.color)?,
            hoist: p.separado,
            mentionable: p.mencionable,
            permissions: bits_opcionales(&p.permisos)?,
        };
        let rol = commands::editar_rol(&self.state, &gid, p.role_id.trim(), &datos, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        Ok(json!({ "rol": rol_json(&rol) }).to_string())
    }

    pub async fn borrar_rol_json(
        &self,
        guild_id: Option<&str>,
        role_id: &str,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::borrar_rol(&self.state, &gid, role_id.trim(), self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn ordenar_roles_json(
        &self,
        guild_id: Option<&str>,
        posiciones: &[Posicion],
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let pares: Vec<(String, u64)> = posiciones
            .iter()
            .map(|p| (p.id.trim().to_string(), p.posicion))
            .collect();
        let texto = commands::reordenar_roles(&self.state, &gid, &pares, self.url())
            .await
            .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn cambiar_rol_json(
        &self,
        guild_id: Option<&str>,
        user_id: &str,
        role_id: &str,
        anadir: bool,
    ) -> Result<String, String> {
        let gid = self.servidor_de(guild_id).await?;
        let texto = commands::cambiar_rol(
            &self.state,
            &gid,
            user_id.trim(),
            role_id.trim(),
            anadir,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn permiso_canal_json(&self, p: &PermisoCanalParams) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let tipo = tipo_de_overwrite(&p.tipo)?;
        let permitir = bits_opcionales(&p.permitir)?.unwrap_or_else(|| "0".to_string());
        let denegar = bits_opcionales(&p.denegar)?.unwrap_or_else(|| "0".to_string());
        let texto = commands::fijar_permiso_canal(
            &self.state,
            &gid,
            p.channel_id.trim(),
            p.target_id.trim(),
            tipo,
            &permitir,
            &denegar,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    pub async fn quitar_permiso_canal_json(
        &self,
        p: &QuitarPermisoCanalParams,
    ) -> Result<String, String> {
        let gid = self.servidor_de(p.guild_id.as_deref()).await?;
        let tipo = tipo_de_overwrite(&p.tipo)?;
        let texto = commands::quitar_permiso_canal(
            &self.state,
            &gid,
            p.channel_id.trim(),
            p.target_id.trim(),
            tipo,
            self.url(),
        )
        .await
        .map_err(|e| self.limpiar(e))?;
        self.mensaje(texto)
    }

    // ------------------------------- escritura: moderación, servidor, invitaciones, webhooks
}
