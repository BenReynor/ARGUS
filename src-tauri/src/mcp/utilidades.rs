use super::*;

/// Minúsculas y sin tildes para comparar textos sueltos («categoría» = «categoria»).
fn normalizar(t: &str) -> String {
    t.trim()
        .to_lowercase()
        .replace('í', "i")
        .replace('á', "a")
        .replace('é', "e")
}

/// Minúsculas y sin tildes, para comparar textos.
pub(super) fn plegar(t: &str) -> String {
    t.trim().chars().map(plegar_char).collect()
}

/// Un carácter en minúscula y sin tilde (siempre devuelve un solo carácter, así
/// los índices del texto plegado coinciden con los del original).
fn plegar_char(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'ä' | 'â' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        c => c,
    }
}

/// Trozo del contenido alrededor de la primera coincidencia (None si no hay).
pub(super) fn fragmento_de(contenido: &str, aguja_plegada: &str) -> Option<String> {
    let chars: Vec<char> = contenido.chars().collect();
    let pleg: Vec<char> = chars.iter().map(|c| plegar_char(*c)).collect();
    let aguja: Vec<char> = aguja_plegada.chars().collect();
    if aguja.is_empty() || aguja.len() > pleg.len() {
        return None;
    }
    let pos = pleg
        .windows(aguja.len())
        .position(|w| w == aguja.as_slice())?;
    let ini = pos.saturating_sub(FRAGMENTO_MAX / 4);
    let fin = (ini + FRAGMENTO_MAX).min(chars.len());
    let mut s: String = chars[ini..fin].iter().collect();
    if ini > 0 {
        s.insert(0, '…');
    }
    if fin < chars.len() {
        s.push('…');
    }
    Some(s)
}

/// 0 = rol, 1 = miembro (igual que `Overwrite::type_`).
/// Discord applies @everyone, combined role overwrites, then the member overwrite.
pub(crate) fn audit_channel_permissions(
    gid: &str,
    owner: Option<&str>,
    member: &crate::state::Member,
    roles: &[crate::state::Role],
    channel: &crate::state::Channel,
) -> u64 {
    let mut bits =
        crate::discord::calcular_permisos(gid, owner, &member.user_id, roles, &member.roles);
    if owner == Some(member.user_id.as_str()) || bits & (1 << 3) != 0 {
        return bits;
    }
    let overwrites = channel.overwrites.as_deref().unwrap_or_default();
    let apply = |bits: u64, allow: u64, deny: u64| (bits & !deny) | allow;
    for o in overwrites.iter().filter(|o| o.type_ == 0 && o.id == gid) {
        bits = apply(
            bits,
            o.allow.parse().unwrap_or(0),
            o.deny.parse().unwrap_or(0),
        );
    }
    let (mut allow, mut deny) = (0, 0);
    for o in overwrites
        .iter()
        .filter(|o| o.type_ == 0 && o.id != gid && member.roles.contains(&o.id))
    {
        allow |= o.allow.parse::<u64>().unwrap_or(0);
        deny |= o.deny.parse::<u64>().unwrap_or(0);
    }
    bits = apply(bits, allow, deny);
    for o in overwrites
        .iter()
        .filter(|o| o.type_ == 1 && o.id == member.user_id)
    {
        bits = apply(
            bits,
            o.allow.parse().unwrap_or(0),
            o.deny.parse().unwrap_or(0),
        );
    }
    bits
}

pub(crate) fn tipo_de_overwrite(t: &str) -> Result<u8, String> {
    match normalizar(t).as_str() {
        "rol" | "role" | "0" => Ok(0),
        "miembro" | "member" | "usuario" | "1" => Ok(1),
        _ => Err("The type must be «rol» or «miembro»".to_string()),
    }
}

pub(super) fn rol_json(r: &Role) -> serde_json::Value {
    let bits = r.permissions.parse::<u64>().unwrap_or(0);
    json!({
        "id": r.id,
        "nombre": r.name,
        "posicion": r.position,
        "color": format!("#{:06x}", r.color),
        "separado": r.hoist,
        "mencionable": r.mentionable,
        "permisos_bits": r.permissions,
        "permisos": crate::discord::nombres_de_permisos(bits),
    })
}

/// Discord's channel type code for a requested type («texto» by default).
/// Shared by creation and by its verification, so both read the type the same way.
pub(super) fn codigo_tipo_canal(tipo: Option<&str>) -> Result<u8, String> {
    match tipo.map(normalizar) {
        None => Ok(0),
        Some(t) => match t.as_str() {
            "texto" | "text" => Ok(0),
            "voz" | "voice" => Ok(2),
            "categoria" | "category" => Ok(4),
            "anuncios" | "announcement" => Ok(5),
            "foro" | "forum" => Ok(15),
            _ => Err(
                "Unsupported channel type: use texto, voz, categoria, anuncios or foro".to_string(),
            ),
        },
    }
}

pub(super) fn tipo_de_canal(t: u8) -> &'static str {
    match t {
        0 => "texto",
        2 => "voz",
        4 => "categoría",
        5 => "anuncios",
        10..=12 => "hilo",
        13 => "escenario",
        15 => "foro",
        16 => "multimedia",
        _ => "otro",
    }
}

pub(super) fn canal_json(c: &Channel) -> serde_json::Value {
    json!({ "id": c.id, "nombre": c.name, "tipo": tipo_de_canal(c.channel_type), "posicion": c.position, "categoria_id": c.parent_id, "tema": c.topic })
}

pub(super) fn miembro_json(m: &Member, roles: &[Role]) -> serde_json::Value {
    let con_nombre: Vec<_> = m
        .roles
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "nombre": roles.iter().find(|r| &r.id == id).map(|r| r.name.clone()),
            })
        })
        .collect();
    json!({
        "id": m.user_id,
        "usuario": m.username,
        "apodo": m.nickname,
        "bot": m.bot,
        "roles": con_nombre,
    })
}
