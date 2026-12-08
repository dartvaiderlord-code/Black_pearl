package com.blackpearl.vpn;
import java.security.SecureRandom;
import org.json.JSONObject;
final class Invitation {
    static final String PUBLIC="tcp://public.easytier.top:11010";
    static final String OWNER_IP="10.126.126.1/24";
    final String room,secret;
    final boolean owner;
    Invitation(String r,String s){this(r,s,false);}
    Invitation(String r,String s,boolean owner){room=r;secret=s;this.owner=owner;}
    static Invitation parse(String value){
        String[] parts=value.trim().split(":",-1);
        if(parts.length!=3||!parts[0].equals("BP1")||!parts[1].matches("[A-Za-z0-9_-]{1,48}")||!parts[2].matches("[0-9a-fA-F]{48}"))throw new IllegalArgumentException("Некорректное приглашение BP1");
        return new Invitation(parts[1],parts[2]);
    }
    static String random(int n){
        byte[] bytes=new byte[n];new SecureRandom().nextBytes(bytes);StringBuilder b=new StringBuilder();
        for(byte v:bytes)b.append(String.format(java.util.Locale.ROOT,"%02x",v&255));return b.toString();
    }
    static Invitation create(){return new Invitation("pearl-"+random(6),random(24),true);}
    String code(){return "BP1:"+room+":"+secret;}
    static String quote(String s){return JSONObject.quote(s).replace("\\/","/");}
    String config(String nick,String peer,int mode){
        return "instance_name = \"black-pearl-android\"\n"+
            "hostname = "+quote(nick)+"\n"+
            (owner?"dhcp = false\nipv4 = \""+OWNER_IP+"\"\n":"dhcp = true\n")+
            "listeners = [\"tcp://0.0.0.0:0\",\"udp://0.0.0.0:0\"]\n"+
            "[network_identity]\nnetwork_name = "+quote(room)+"\nnetwork_secret = "+quote(secret)+"\n"+
            (peer.isEmpty()?"":"[[peer]]\nuri = "+quote(peer)+"\n")+
            "[flags]\ndefault_protocol = \"udp\"\nbind_device = false\nno_tun = false\n"+
            "latency_first = "+(mode==1)+"\nmtu = "+(mode==2?1280:1360)+"\n";
    }
}
