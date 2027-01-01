//! Clean-room `[MS-OVBA]` `vbaProject.bin` builder.

use crate::cfb::{build_cfb_v3, CfbNode};
use crate::compression::compress_ovba;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Ppt,
    Xl,
}

fn push_utf16le(buf: &mut Vec<u8>, s: &str) {
    for unit in s.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
}

fn utf16le_bytes(s: &str) -> Vec<u8> {
    let mut b = Vec::with_capacity(s.len() * 2);
    push_utf16le(&mut b, s);
    b
}

fn push_rec_u16(buf: &mut Vec<u8>, id: u16, val: u16) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.extend_from_slice(&val.to_le_bytes());
}

fn push_rec_u32(buf: &mut Vec<u8>, id: u16, val: u32) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&4u32.to_le_bytes());
    buf.extend_from_slice(&val.to_le_bytes());
}

fn push_rec_bytes(buf: &mut Vec<u8>, id: u16, bytes: &[u8]) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn push_reference(buf: &mut Vec<u8>, name: &str, libid: &str) {
    let name_mbcs = name.as_bytes();
    let name_u16 = utf16le_bytes(name);
    push_rec_bytes(buf, 0x0016, name_mbcs);
    push_rec_bytes(buf, 0x003E, &name_u16);

    let libid_bytes = libid.as_bytes();
    let rec_size = (4 + libid_bytes.len() + 4 + 2) as u32;
    buf.extend_from_slice(&0x000Du16.to_le_bytes());
    buf.extend_from_slice(&rec_size.to_le_bytes());
    buf.extend_from_slice(&(libid_bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(libid_bytes);
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
}

pub fn normalize_module_source(module_name: &str, raw_source: &str) -> String {
    let normalized = raw_source.replace("\r\n", "\n").replace('\r', "\n");
    let header = format!("Attribute VB_Name = \"{module_name}\"");
    let body = if normalized.trim_start().starts_with("Attribute VB_Name") {
        normalized
    } else {
        format!("{header}\n{normalized}")
    };
    body.replace('\n', "\r\n")
}

/// One code module: its name, and whether it belongs to the workbook or a sheet.
type Module<'a> = (&'a str, bool);

fn build_dir_stream(project_name: &str, modules: &[Module], target: TargetKind) -> Vec<u8> {
    let mut dir = Vec::with_capacity(512);

    // PROJECTINFORMATION
    push_rec_u32(&mut dir, 0x0001, 0x0000_0003); // PROJECTSYSKIND (64-bit)
    push_rec_u32(&mut dir, 0x004A, 0x0000_0003); // PROJECTCOMPATVERSION
    push_rec_u32(&mut dir, 0x0002, 0x0000_0409); // PROJECTLCID (en-US)
    push_rec_u32(&mut dir, 0x0014, 0x0000_0409); // PROJECTLCIDINVOKE
    push_rec_u16(&mut dir, 0x0003, 0x04E4);      // PROJECTCODEPAGE (Windows-1252)
    push_rec_bytes(&mut dir, 0x0004, project_name.as_bytes());
    push_rec_bytes(&mut dir, 0x0005, &[]);       // PROJECTDOCSTRING
    push_rec_bytes(&mut dir, 0x0040, &[]);       // PROJECTDOCSTRINGUNICODE
    push_rec_bytes(&mut dir, 0x0006, &[]);       // PROJECTHELPFILEPATH
    push_rec_bytes(&mut dir, 0x003D, &[]);       // PROJECTHELPFILEPATH2
    push_rec_u32(&mut dir, 0x0007, 0);           // PROJECTHELPCONTEXT
    push_rec_u32(&mut dir, 0x0008, 0);           // PROJECTLIBFLAGS

    // PROJECTVERSION: fixed Reserved size = 4, payload = Major(u32) + Minor(u16)
    dir.extend_from_slice(&0x0009u16.to_le_bytes());
    dir.extend_from_slice(&4u32.to_le_bytes());
    dir.extend_from_slice(&1u32.to_le_bytes());
    dir.extend_from_slice(&0u16.to_le_bytes());

    push_rec_bytes(&mut dir, 0x000C, &[]);       // PROJECTCONSTANTS
    push_rec_bytes(&mut dir, 0x003C, &[]);       // PROJECTCONSTANTSUNICODE

    // Public Microsoft Office COM typelib references.
    push_reference(
        &mut dir,
        "stdole",
        "*\\G{00020430-0000-0000-C000-000000000046}#2.0#0#C:\\Windows\\System32\\stdole2.tlb#OLE Automation",
    );
    push_reference(
        &mut dir,
        "Office",
        "*\\G{2DF8D04C-5BFA-101B-BDE5-00AA0044DE52}#2.8#0#C:\\Program Files\\Common Files\\Microsoft Shared\\OFFICE16\\MSO.DLL#Microsoft Office 16.0 Object Library",
    );
    match target {
        TargetKind::Ppt => push_reference(
            &mut dir,
            "PowerPoint",
            "*\\G{91493440-5A91-11CF-8700-00AA0060263B}#2.c#0#C:\\Program Files\\Microsoft Office\\Root\\Office16\\MSPPT.OLB#Microsoft PowerPoint 16.0 Object Library",
        ),
        TargetKind::Xl => push_reference(
            &mut dir,
            "Excel",
            "*\\G{00020813-0000-0000-C000-000000000046}#1.9#0#C:\\Program Files\\Microsoft Office\\Root\\Office16\\EXCEL.EXE#Microsoft Excel 16.0 Object Library",
        ),
    }

    // PROJECTMODULES
    push_rec_u16(&mut dir, 0x000F, modules.len() as u16);
    push_rec_u16(&mut dir, 0x0013, 0xFFFF);

    for &(module_name, is_document) in modules {
        let mod_mbcs = module_name.as_bytes();
        let mod_u16 = utf16le_bytes(module_name);
        push_rec_bytes(&mut dir, 0x0019, mod_mbcs);  // MODULENAME
        push_rec_bytes(&mut dir, 0x0047, &mod_u16);  // MODULENAMEUNICODE
        push_rec_bytes(&mut dir, 0x001A, mod_mbcs);  // MODULESTREAMNAME
        push_rec_bytes(&mut dir, 0x0032, &mod_u16);  // MODULESTREAMNAMEUNICODE
        push_rec_bytes(&mut dir, 0x001C, &[]);       // MODULEDOCSTRING
        push_rec_bytes(&mut dir, 0x0048, &[]);       // MODULEDOCSTRINGUNICODE
        push_rec_u32(&mut dir, 0x0031, 0);           // MODULEOFFSET (TextOffset = 0)
        push_rec_u32(&mut dir, 0x001E, 0);           // MODULEHELPCONTEXT
        push_rec_u16(&mut dir, 0x002C, 0xFFFF);      // MODULECOOKIE
        let module_type: u16 = if is_document { 0x0022 } else { 0x0021 };
        dir.extend_from_slice(&module_type.to_le_bytes()); // MODULETYPE
        dir.extend_from_slice(&0u32.to_le_bytes());
        dir.extend_from_slice(&0x002Bu16.to_le_bytes()); // MODULETERMINATOR
        dir.extend_from_slice(&0u32.to_le_bytes());
    }

    // PROJECT TERMINATOR
    dir.extend_from_slice(&0x0010u16.to_le_bytes());
    dir.extend_from_slice(&0u32.to_le_bytes());

    dir
}

fn build_project_stream(project_name: &str, modules: &[Module]) -> Vec<u8> {
    let listed: String = modules
        .iter()
        .map(|&(name, is_document)| if is_document { format!("Document={name}/&H00000000\r\n") } else { format!("Module={name}\r\n") })
        .collect();
    let windows: String = modules.iter().map(|(name, _)| format!("{name}=0, 0, 0, 0, C\r\n")).collect();
    let text = format!(
        "ID=\"{{C0450171-C4AF-4A01-9E01-202600000001}}\"\r\n\
         {listed}\
         Name=\"{project_name}\"\r\n\
         HelpContextID=\"0\"\r\n\
         VersionCompatible32=\"393222000\"\r\n\
         \r\n\
         [Workspace]\r\n\
         {windows}"
    );
    text.into_bytes()
}

fn build_projectwm_stream(modules: &[Module]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, _) in modules {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        push_utf16le(&mut out, name);
        out.extend_from_slice(&[0, 0]);
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// `documents` are the modules of the workbook and its sheets, each with its name and source.
pub fn build_vba_project_bin(
    project_name: &str,
    module_name: &str,
    vba_source: &str,
    documents: &[(&str, String)],
    target: TargetKind,
) -> Result<Vec<u8>, String> {
    let sources: Vec<(&str, &str, bool)> = documents
        .iter()
        .map(|(name, source)| (*name, source.as_str(), true))
        .chain([(module_name, vba_source, false)])
        .collect();
    if let Some((name, ..)) = sources.iter().find(|(name, ..)| !name.is_ascii() || name.is_empty() || name.len() > 31) {
        return Err(format!("invalid VBA module name: {name}"));
    }
    let modules: Vec<Module> = sources.iter().map(|&(name, _, is_document)| (name, is_document)).collect();
    let dir_raw = build_dir_stream(project_name, &modules, target);
    let dir_compressed = compress_ovba(&dir_raw);

    // Version=0xFFFF instructs PowerPoint VBA 7.1 to recompile from compressed source on load.
    let vba_project_hdr = vec![0xCC, 0x61, 0xFF, 0xFF, 0x00, 0x00, 0x00];

    let mut streams = vec![CfbNode::stream("_VBA_PROJECT", vba_project_hdr), CfbNode::stream("dir", dir_compressed)];
    for (name, source, _) in &sources {
        streams.push(CfbNode::stream(*name, compress_ovba(normalize_module_source(name, source).as_bytes())));
    }

    build_cfb_v3(vec![
        CfbNode::stream("PROJECT", build_project_stream(project_name, &modules)),
        CfbNode::stream("PROJECTwm", build_projectwm_stream(&modules)),
        CfbNode::storage("VBA", streams),
    ])
}
