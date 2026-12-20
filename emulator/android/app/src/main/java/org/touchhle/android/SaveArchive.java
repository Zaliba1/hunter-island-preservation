/* SPDX-License-Identifier: MPL-2.0 */
package org.touchhle.android;

import org.json.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.nio.file.attribute.FileTime;
import java.security.MessageDigest;
import java.time.Instant;
import java.util.*;
import java.util.regex.*;
import java.util.stream.Stream;
import java.util.zip.*;

/** One contract for exported checkpoints, desktop diagnostics and Android imports. */
final class SaveArchive {
    static final int MAX_ENTRIES=10000, MAX_MANIFEST=1024*1024;
    private static final long FILE_LIMIT=SaveStore.MAX_FILE, TOTAL_LIMIT=SaveStore.MAX_TOTAL;
    static final long MAX_CHECKPOINT=64L*1024*1024;
    private static final Pattern SAVE=Pattern.compile("guest-data/Documents/saves([0-9]+)/sv_([0-9]+)");
    static final class Summary {
        final SortedSet<String> slots=new TreeSet<>();
        final TreeMap<String,String> digests=new TreeMap<>();
        final TreeMap<String,Long> times=new TreeMap<>();
        String profile;
        int guestFiles;
        boolean incomplete;
        void add(String path,long size,String hash,boolean required) throws IOException {
            if (!path.startsWith("guest-data/")) return;
            guestFiles++;
            digests.put(path,hash);
            Matcher m=SAVE.matcher(path);
            if(m.matches()) {
                try {
                    if(size<=0 || size>MAX_CHECKPOINT)throw new NumberFormatException();
                    Long.parseUnsignedLong(m.group(1));
                    Long.parseUnsignedLong(m.group(2));
                } catch(NumberFormatException invalid) {
                    incomplete=true;
                    if(required)throw new IOException("Empty, oversized or invalid checkpoint. The current save was not replaced.");
                    return;
                }
                slots.add(m.group(1));
            }
        }
        void requireCheckpoint() throws IOException {
            if(slots.isEmpty())throw new IOException("No in-game checkpoint found. Save in the game before exporting.");
        }
    }
    private static String hex(byte[] data){
        StringBuilder out=new StringBuilder();
        for(byte b:data)out.append(String.format(Locale.ROOT,"%02x",b&255));
        return out.toString();
    }
    private static byte[] bounded(InputStream in,int max)throws IOException{
        ByteArrayOutputStream bytes=new ByteArrayOutputStream();byte[] b=new byte[16384];
        for(int n;(n=in.read(b))!=-1;){
            if(bytes.size()+n>max)throw new IOException("Backup manifest is too large");
            bytes.write(b,0,n);
        }
        return bytes.toByteArray();
    }
    static String name(String name) throws IOException {
        if(name.isEmpty() || name.startsWith("/") || name.contains("\\") || name.contains(":"))throw new IOException("Unsafe backup path");
        if(name.toLowerCase(Locale.ROOT).endsWith(".ipa"))throw new IOException("Choose a save ZIP instead of an IPA");
        for(String part:name.split("/",-1)) {
            String base=part.split("\\.",2)[0].toUpperCase(Locale.ROOT);
            if(part.isEmpty() || part.equals(".") || part.equals("..") || part.getBytes(StandardCharsets.UTF_8).length>255
                || part.endsWith(" ") || part.endsWith(".")
                || base.matches("CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]"))throw new IOException("Invalid backup path");
            for(char c:part.toCharArray())if(c<32 || "<>\"|?*".indexOf(c)>=0)throw new IOException("Invalid filename");
        }
        return name;
    }
    static JSONObject record(Path file) throws Exception {
        if(!Files.isRegularFile(file,LinkOption.NOFOLLOW_LINKS))throw new IOException("Invalid save file");
        long before=Files.size(file);FileTime stamp=Files.getLastModifiedTime(file);
        if(before>FILE_LIMIT || stamp.toMillis()<0)throw new IOException("Invalid file size or timestamp");
        MessageDigest sha=MessageDigest.getInstance("SHA-256");long size=0;
        try(InputStream in=Files.newInputStream(file)){
            byte[] b=new byte[16384];for(int n;(n=in.read(b))!=-1;){
                size+=n;if(size>FILE_LIMIT)throw new IOException("File is too large");sha.update(b,0,n);
            }
        }
        if(size!=before || size!=Files.size(file) || !stamp.equals(Files.getLastModifiedTime(file)))throw new IOException("The save changed during backup");
        return new JSONObject().put("bytes",size).put("sha256",hex(sha.digest())).put("mtime_ns",Math.multiplyExact(stamp.toMillis(),1000000L));
    }
    static TreeMap<String,Path> files(Path root)throws IOException{
        TreeMap<String,Path> files=new TreeMap<>();Set<String> seen=new HashSet<>();
        if(!Files.exists(root,LinkOption.NOFOLLOW_LINKS))return files;
        if(!Files.isDirectory(root,LinkOption.NOFOLLOW_LINKS))throw new IOException("Expected a regular profile folder");
        try(Stream<Path> stream=Files.walk(root)){
            Iterator<Path> entries=stream.iterator();
            while(entries.hasNext()){
                Path p=entries.next();
                if(Files.isDirectory(p,LinkOption.NOFOLLOW_LINKS))continue;
                if(!Files.isRegularFile(p,LinkOption.NOFOLLOW_LINKS))throw new IOException("Invalid file in save folder");
                String key=name("guest-data/"+root.relativize(p).toString().replace(File.separatorChar,'/'));
                if(!seen.add(key.toLowerCase(Locale.ROOT)))throw new IOException("Duplicate save filename");
                if(files.size()>=MAX_ENTRIES-1)throw new IOException("Too many save files");
                files.put(key,p);
            }
        }
        return files;
    }
    static Summary write(Path root,String profile,Path archive,boolean checkpointRequired)throws Exception{
        TreeMap<String,Path> files=files(root);
        Summary info=new Summary();info.profile=profile;
        long total=0;JSONObject records=new JSONObject();
        for(Map.Entry<String,Path> entry:files.entrySet()){
            JSONObject record=record(entry.getValue());long n=record.getLong("bytes");
            total+=n;if(total>TOTAL_LIMIT)throw new IOException("Backup is too large");
            String path=entry.getKey();
            // A private pre-import archive may contain only old preferences or an incomplete profile.
            info.add(path,n,record.getString("sha256"),checkpointRequired);
            info.times.put(path,record.getLong("mtime_ns"));
            records.put(path,record);
        }
        if(checkpointRequired)info.requireCheckpoint();
        JSONObject manifest=new JSONObject().put("schema",SaveStore.SCHEMA).put("bundle",IpaInspector.BUNDLE)
            .put("profile",profile).put("kind",info.slots.isEmpty() || info.incomplete ? "private-profile-recovery" : "game-save-and-diagnostics")
            .put("emulator_savestate",false)
            .put("created_utc",Instant.now().toString()).put("producer","Hunter Island Android "+BuildConfig.VERSION_NAME)
            .put("files",records).put("save_files",new JSONArray(files.keySet()));
        byte[] raw=manifest.toString().getBytes(StandardCharsets.UTF_8);
        if(raw.length>MAX_MANIFEST)throw new IOException("Backup manifest would exceed the import limit");
        try(ZipOutputStream zip=new ZipOutputStream(Files.newOutputStream(archive))){
            zip.putNextEntry(new ZipEntry("manifest.json"));zip.write(raw);zip.closeEntry();
            for(Map.Entry<String,Path> e:files.entrySet()){
                zip.putNextEntry(new ZipEntry(e.getKey()));Files.copy(e.getValue(),zip);zip.closeEntry();
            }
        }
        Summary checked=read(archive,null,checkpointRequired);
        if(!checked.digests.equals(info.digests) || !checked.times.equals(info.times)
                || !profile.equals(checked.profile))throw new IOException("Could not verify backup");
        return checked;
    }
    /** A null destination validates without writing guest data. */
    static Summary read(Path archive,Path stage,boolean checkpointRequired)throws Exception{
        if(!Files.isRegularFile(archive,LinkOption.NOFOLLOW_LINKS) || Files.size(archive)>TOTAL_LIMIT)throw new IOException("Invalid or oversized save ZIP");
        Summary result=new Summary();Set<String> seen=new HashSet<>();long total=0;
        try(ZipFile zip=new ZipFile(archive.toFile())){
            ZipEntry manifest=zip.getEntry("manifest.json");
            if(manifest==null || zip.size()>MAX_ENTRIES || manifest.getSize()>MAX_MANIFEST)throw new IOException("Invalid save manifest or entry count");
            byte[] raw;
            try(InputStream in=zip.getInputStream(manifest)){raw=bounded(in,MAX_MANIFEST);}
            // ZipFile streams do not consistently verify CRC on every runtime.
            CRC32 crc=new CRC32();crc.update(raw);
            if(raw.length!=manifest.getSize() || crc.getValue()!=manifest.getCrc())throw new IOException("Damaged save manifest");
            JSONObject m=new JSONObject(new String(raw,StandardCharsets.UTF_8));
            if(!SaveStore.SCHEMA.equals(m.optString("schema")) || !IpaInspector.BUNDLE.equals(m.optString("bundle"))
                || !Boolean.FALSE.equals(m.opt("emulator_savestate")))throw new IOException("Choose a compatible Hunter Island backup");
            result.profile=m.has("profile") ? m.getString("profile") : null;
            if(result.profile!=null && !SaveStore.knownProfile(result.profile))throw new IOException("Unknown profile in the save ZIP");
            JSONObject expected=m.getJSONObject("files");
            if(expected.length()!=zip.size()-1)throw new IOException("The manifest does not match the ZIP");
            byte[] b=new byte[16384];
            for(Enumeration<? extends ZipEntry> it=zip.entries();it.hasMoreElements();){
                ZipEntry entry=it.nextElement();String path=name(entry.getName());
                if(entry.isDirectory() || !seen.add(path.toLowerCase(Locale.ROOT)))throw new IOException("Duplicate or invalid ZIP entries");
                if(path.equals("manifest.json"))continue;
                boolean guest=path.startsWith("guest-data/");
                if(!guest && !path.startsWith("diagnostics/"))throw new IOException("Unexpected package contents");
                JSONObject want=expected.getJSONObject(path);
                long declared=number(want,"bytes");
                if(declared>FILE_LIMIT || declared!=entry.getSize() || declared>TOTAL_LIMIT-total)throw new IOException("Invalid backup size");
                Path dest=guest && stage!=null ? stage.resolve(path.substring("guest-data/".length())) : null;
                if(dest!=null){
                    if(!dest.normalize().startsWith(stage))throw new IOException("Unsafe destination path");
                    Files.createDirectories(dest.getParent());
                }
                MessageDigest digest=MessageDigest.getInstance("SHA-256");long size=0;crc.reset();
                try(InputStream in=zip.getInputStream(entry);OutputStream out=dest==null?null:Files.newOutputStream(dest,StandardOpenOption.CREATE_NEW)){
                    for(int n;(n=in.read(b))!=-1;){
                        size+=n;if(size>declared)throw new IOException("Invalid backup length");
                        crc.update(b,0,n);digest.update(b,0,n);if(out!=null)out.write(b,0,n);
                    }
                }
                String hash=hex(digest.digest());
                if(size!=declared || crc.getValue()!=entry.getCrc() || !hash.equals(want.getString("sha256")))throw new IOException("Checksum mismatch");
                total+=size;
                if(guest && want.has("mtime_ns")){
                    long time=number(want,"mtime_ns");
                    result.times.put(path,time);
                    if(dest!=null)Files.setLastModifiedTime(dest,FileTime.fromMillis(time/1000000));
                }
                result.add(path,size,hash,checkpointRequired);
            }
            if(m.has("save_files")){
                JSONArray list=m.getJSONArray("save_files");Set<String> declared=new HashSet<>();
                for(int i=0;i<list.length();i++)declared.add(list.getString(i));
                if(declared.size()!=list.length() || !declared.equals(result.digests.keySet()))throw new IOException("Save file list mismatch");
            }
        }
        if(checkpointRequired)result.requireCheckpoint();
        return result;
    }
    private static long number(JSONObject obj,String key)throws Exception{
        Object value=obj.get(key);
        if(!(value instanceof Long || value instanceof Integer) || ((Number)value).longValue()<0)throw new IOException("Invalid "+key);
        return ((Number)value).longValue();
    }
}
