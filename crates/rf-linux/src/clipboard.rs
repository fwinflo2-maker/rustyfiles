use std::{io::Write, os::unix::ffi::OsStringExt, path::PathBuf, process::{Command,Stdio}, sync::{Mutex,atomic::{AtomicU32,Ordering}}};
use crate::fileops::Transfer;

pub enum Content { Png(Vec<u8>), Rgba { w:u32,h:u32,rgba:Vec<u8> }, Text(String) }
const GNOME:&str="x-special/gnome-copied-files";
const URI:&str="text/uri-list";
static SERIAL:AtomicU32=AtomicU32::new(0);
static LOCK:Mutex<()>=Mutex::new(());
pub fn sequence()->u32 { SERIAL.load(Ordering::Acquire) }
fn wayland()->bool { std::env::var_os("WAYLAND_DISPLAY").is_some() }
fn command(write:bool,mime:&str)->Command {
    let mut c=Command::new("timeout");
    c.args(["5s"]);
    if wayland() {
        if write { c.args(["wl-copy","--type",mime]); }
        else { c.args(["wl-paste","--no-newline","--type",mime]); }
    } else {
        c.args(["xclip","-selection","clipboard","-target",mime,if write {"-in"} else {"-out"}]);
    }
    c
}
fn put(mime:&str,data:&[u8])->anyhow::Result<()> {
    let _lock=LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut child=command(true,mime).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let result=child.stdin.take().unwrap().write_all(data);
    let status=child.wait()?;
    result?;
    anyhow::ensure!(status.success(),"Clipboard write failed ({status})");
    SERIAL.fetch_add(1,Ordering::Release);
    Ok(())
}
fn read(mime:&str)->Option<Vec<u8>> {
    let out=command(false,mime).output().ok()?;
    out.status.success().then_some(out.stdout)
}
pub fn clear(_:isize)->anyhow::Result<()> { put("text/plain",b"") }
pub fn set_files(_:isize,paths:&[PathBuf],kind:Transfer)->anyhow::Result<()> {
    let mut data=String::from(if kind==Transfer::Move {"cut"} else {"copy"});
    for path in paths {
        data.push('\n');
        data.push_str(&crate::fileactions::file_uri(&std::path::absolute(path)?));
    }
    put(GNOME,data.as_bytes())
}
pub fn local_uri(uri:&str)->Option<PathBuf> {
    let s=uri.strip_prefix("file://")?;
    let s=s.strip_prefix("localhost/").map(|p|format!("/{p}")).unwrap_or_else(||s.to_owned());
    if !s.starts_with('/') || s.contains(['?','#']) {return None}
    let mut bytes=Vec::new();
    let mut it=s.bytes();
    while let Some(b)=it.next(){
        let b=if b==b'%' { ((it.next()? as char).to_digit(16)?*16+(it.next()? as char).to_digit(16)?) as u8 } else { b };
        if b==0 {return None}
        bytes.push(b);
    }
    let p=PathBuf::from(std::ffi::OsString::from_vec(bytes));
    if p.file_name().is_none() || p.components().any(|c|c==std::path::Component::ParentDir){return None}
    Some(p)
}
fn parse(data:&[u8],gnome:bool)->Option<(Vec<PathBuf>,Transfer)> {
    let mut lines=std::str::from_utf8(data).ok()?.trim_end_matches('\0').lines();
    let kind=if gnome {match lines.next()? {"cut"=>Transfer::Move,"copy"=>Transfer::Copy,_=>return None}} else {Transfer::Copy};
    let mut paths=Vec::new();
    for line in lines.filter(|s|!s.is_empty()&&!s.starts_with('#')){
        let p=local_uri(line)?;
        if !paths.contains(&p){paths.push(p)}
    }
    (!paths.is_empty()).then_some((paths,kind))
}
pub fn get_files(_:isize)->anyhow::Result<Option<(Vec<PathBuf>,Transfer)>> {
    let _lock=LOCK.lock().unwrap_or_else(|e|e.into_inner());
    Ok(read(GNOME).and_then(|d|parse(&d,true)).or_else(||read(URI).and_then(|d|parse(&d,false))))
}
// Menus are rendered on the UI thread. Inspect the selection only on paste.
pub fn can_paste()->bool {wayland()||std::env::var_os("DISPLAY").is_some()}
pub fn has_files()->bool {can_paste()}
pub fn get_content(_:isize)->anyhow::Result<Option<Content>> {
    if let Some(d)=read("image/png").filter(|d|d.starts_with(b"\x89PNG\r\n\x1a\n")) {return Ok(Some(Content::Png(d)))}
    Ok(read("text/plain;charset=utf-8").or_else(||read("UTF8_STRING")).and_then(|d|String::from_utf8(d).ok()).filter(|s|!s.is_empty()).map(Content::Text))
}
pub fn set_image(_:isize,_:u32,_:u32,_:&[u8],png:&[u8])->anyhow::Result<()> {put("image/png",png)}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn selection_formats(){
        assert_eq!(parse(b"cut\nfile:///tmp/a%20b\nfile:///tmp/%C3%A1",true),Some((vec![PathBuf::from("/tmp/a b"),PathBuf::from("/tmp/á")],Transfer::Move)));
        assert_eq!(parse(b"# comment\r\nfile://localhost/tmp/a\r\n",false),Some((vec![PathBuf::from("/tmp/a")],Transfer::Copy)));
    }
    #[test] fn invalid_selection(){
        for u in ["file://server/share","file:///","file:///tmp/%00","file:///tmp/../x","file:///tmp/%GG","https://example.org"] {assert!(local_uri(u).is_none())}
    }
}
