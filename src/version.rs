//! Rozwiązana (połączona) wersja gotowa do instalacji i uruchomienia.

use std::collections::HashSet;
use std::fs;

use anyhow::{anyhow, bail, Context, Result};

use crate::manifest::{Arguments, Artifact, AssetIndexRef, JavaVersion, Library, RawVersion};
use crate::paths::Paths;

#[derive(Clone, Debug)]
pub struct VersionJson {
    /// Id wersji (np. `1.21.4` albo `fabric-loader-0.16.9-1.21.4`).
    pub id: String,
    /// Id wersji, której plik .jar jest klientem gry.
    pub jar_id: String,
    pub client: Option<Artifact>,
    pub main_class: String,
    pub asset_index: AssetIndexRef,
    pub libraries: Vec<Library>,
    pub arguments: Option<Arguments>,
    pub minecraft_arguments: Option<String>,
    pub java_version: Option<JavaVersion>,
    pub kind: String,
}

pub fn read_raw(paths: &Paths, id: &str) -> Result<RawVersion> {
    let p = paths.version_json(id);
    let text = fs::read_to_string(&p).with_context(|| format!("Brak pliku wersji {}", p.display()))?;
    serde_json::from_str(&text).with_context(|| format!("Uszkodzony plik wersji {}", p.display()))
}

/// Wczytuje wersję z dysku i scala ją z wersjami nadrzędnymi.
pub fn load_resolved(paths: &Paths, id: &str) -> Result<VersionJson> {
    let mut chain = vec![read_raw(paths, id)?];
    while let Some(parent) = chain.last().unwrap().inherits_from.clone() {
        if chain.len() > 8 {
            bail!("Zbyt długi łańcuch dziedziczenia wersji {id}");
        }
        chain.push(read_raw(paths, &parent)?);
    }
    resolve_chain(chain)
}

/// `chain[0]` to wersja potomna, ostatni element – wersja bazowa.
pub fn resolve_chain(chain: Vec<RawVersion>) -> Result<VersionJson> {
    let mut it = chain.into_iter().rev();
    let base = it.next().ok_or_else(|| anyhow!("Pusta wersja"))?;
    let mut v = VersionJson {
        jar_id: base.id.clone(),
        client: base.downloads.and_then(|d| d.client),
        main_class: base.main_class.ok_or_else(|| anyhow!("Wersja {} nie ma mainClass", base.id))?,
        asset_index: base
            .asset_index
            .ok_or_else(|| anyhow!("Wersja {} nie ma assetIndex", base.id))?,
        libraries: base.libraries,
        arguments: base.arguments,
        minecraft_arguments: base.minecraft_arguments,
        java_version: base.java_version,
        kind: base.kind.unwrap_or_else(|| "release".into()),
        id: base.id,
    };

    for child in it {
        // Biblioteki potomka mają pierwszeństwo (np. nowszy ASM z Fabrica).
        let keys: HashSet<String> = child.libraries.iter().map(Library::key).collect();
        let mut libs = child.libraries;
        libs.extend(v.libraries.into_iter().filter(|l| !keys.contains(&l.key())));
        v.libraries = libs;

        v.arguments = match (v.arguments.take(), child.arguments) {
            (Some(mut p), Some(c)) => {
                p.game.extend(c.game);
                p.jvm.extend(c.jvm);
                Some(p)
            }
            (p, c) => c.or(p),
        };
        if child.minecraft_arguments.is_some() {
            v.minecraft_arguments = child.minecraft_arguments;
        }
        if let Some(m) = child.main_class {
            v.main_class = m;
        }
        if let Some(a) = child.asset_index {
            v.asset_index = a;
        }
        if let Some(c) = child.downloads.and_then(|d| d.client) {
            v.client = Some(c);
            v.jar_id = child.id.clone();
        }
        if child.java_version.is_some() {
            v.java_version = child.java_version;
        }
        if let Some(k) = child.kind {
            v.kind = k;
        }
        v.id = child.id;
    }

    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const VANILLA: &str = r#"{
      "id": "1.21.4", "type": "release", "mainClass": "net.minecraft.client.main.Main",
      "assetIndex": {"id":"19","sha1":"a","size":1,"url":"u"},
      "downloads": {"client": {"sha1":"c","size":1,"url":"client-url"}},
      "javaVersion": {"component":"java-runtime-delta","majorVersion":21},
      "libraries": [
        {"name":"org.ow2.asm:asm:9.3","downloads":{"artifact":{"path":"old-asm.jar","sha1":"x","size":1,"url":"u"}}},
        {"name":"com.mojang:brigadier:1.3.10","downloads":{"artifact":{"path":"b.jar","sha1":"x","size":1,"url":"u"}}}
      ],
      "arguments": {"game": ["--username","${auth_player_name}"], "jvm": ["-cp","${classpath}"]}
    }"#;

    pub const FABRIC: &str = r#"{
      "id": "fabric-loader-0.16.9-1.21.4", "inheritsFrom": "1.21.4", "type": "release",
      "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
      "arguments": {"game": [], "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "]},
      "libraries": [
        {"name":"org.ow2.asm:asm:9.7.1","url":"https://maven.fabricmc.net/","sha1":"s","size":5},
        {"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}
      ]
    }"#;

    #[test]
    fn fabric_merge() {
        let chain = vec![
            serde_json::from_str::<RawVersion>(FABRIC).unwrap(),
            serde_json::from_str::<RawVersion>(VANILLA).unwrap(),
        ];
        let v = resolve_chain(chain).unwrap();
        assert_eq!(v.id, "fabric-loader-0.16.9-1.21.4");
        assert_eq!(v.jar_id, "1.21.4");
        assert_eq!(v.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");
        let names: Vec<_> = v.libraries.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            ["org.ow2.asm:asm:9.7.1", "net.fabricmc:fabric-loader:0.16.9", "com.mojang:brigadier:1.3.10"]
        );
        let a = v.arguments.unwrap();
        assert_eq!(a.jvm.len(), 3);
        assert_eq!(v.java_version.unwrap().component, "java-runtime-delta");
        assert_eq!(v.client.unwrap().url, "client-url");
    }

    #[test]
    fn legacy_with_loader() {
        let base = r#"{"id":"1.12.2","mainClass":"net.minecraft.client.main.Main",
            "assetIndex":{"id":"1.12","sha1":"a","size":1,"url":"u"},
            "downloads":{"client":{"sha1":"c","size":1,"url":"u"}},
            "minecraftArguments":"--username ${auth_player_name}"}"#;
        let child = r#"{"id":"fabric-loader-x-1.12.2","inheritsFrom":"1.12.2",
            "mainClass":"Knot","arguments":{"game":[],"jvm":[]},"libraries":[]}"#;
        let v = resolve_chain(vec![
            serde_json::from_str(child).unwrap(),
            serde_json::from_str(base).unwrap(),
        ])
        .unwrap();
        assert_eq!(v.minecraft_arguments.as_deref(), Some("--username ${auth_player_name}"));
        assert_eq!(v.main_class, "Knot");
    }

    #[test]
    fn library_keys() {
        let l: Library = serde_json::from_str(r#"{"name":"org.lwjgl:lwjgl:3.3.3:natives-windows"}"#).unwrap();
        assert_eq!(l.key(), "org.lwjgl:lwjgl:natives-windows");
        let l: Library = serde_json::from_str(r#"{"name":"org.lwjgl:lwjgl:3.3.3"}"#).unwrap();
        assert_eq!(l.key(), "org.lwjgl:lwjgl");
    }
}
