package com.blackpearl.vpn;
import java.security.SecureRandom;
import org.json.JSONObject;
final class Invitation {
    static final String PUBLIC="auto";
    static final String[] SHARED={"tcp://public.easytier.top:11010","udp://public.easytier.top:11010","tcp://public.easytier.cn:11010","udp://public.easytier.cn:11010"};
    static boolean privateHint(String s){
        if(!s.matches("[0-9]{1,3}(\\.[0-9]{1,3}){3}"))return false;
        String[] p=s.split("\\.");int[] n=new int[4];
        for(int i=0;i<4;i++){n[i]=Integer.parseInt(p[i]);if(n[i]>255||!Integer.toString(n[i]).equals(p[i]))return false;}
        return (n[0]==10||n[0]==172&&n[1]>=16&&n[1]<=31||n[0]==192&&n[1]==168)
            && !(n[0]==10&&((n[1]==77&&n[2]==77)||(n[1]==126&&n[2]==126)));
    }
    static final String OWNER_IP="10.77.77.7/24";
    static final String LEGACY_OWNER_IP="10.126.126.1/24";
    private static final String[][] PIRATE_NAMES={
        {"bp-treasure-island","Остров сокровищ"},
        {"bp-freedom-island","Остров свободы"},
        {"bp-jacks-tavern","Трактир Джека"},
        {"bp-rum-hold","Трюм с ромом"},
        {"bp-pirate-drakkar","Пиратский драккар"},
        {"bp-skull-bay","Бухта черепов"},
        {"bp-black-sails","Чёрные паруса"},
        {"bp-tortuga","Тортуга"},
        {"bp-dead-mans-chest","Сундук мертвеца"},
        {"bp-captains-cabin","Каюта капитана"},
        {"bp-golden-anchor","Золотой якорь"},
        {"bp-smugglers-cove","Бухта контрабандистов"},
        {"bp-sea-wolf","Морской волк"},
        {"bp-ghost-ship","Корабль-призрак"},
        {"bp-seven-seas","Семь морей"},
        {"bp-davy-jones-locker","Рундук Дейви Джонса"},
        {"bp-krakens-lair","Логово кракена"},
        {"bp-free-corsairs","Вольные корсары"},
        {"bp-cursed-galleon","Проклятый галеон"},
        {"bp-rum-barrel","Бочка рома"},
        {"bp-jolly-roger","Весёлый Роджер"},
        {"bp-captains-treasure","Сокровища капитана"},
        {"bp-forgotten-port","Забытый порт"},
        {"bp-storm-island","Остров штормов"},
    };
    static int pirateIndex(String room){
        int cut=room.lastIndexOf('-');
        if(cut<0||!room.substring(cut+1).matches("[0-9a-fA-F]{12}"))return -1;
        String prefix=room.substring(0,cut);
        for(int i=0;i<PIRATE_NAMES.length;i++)if(PIRATE_NAMES[i][0].equals(prefix))return i;
        return -1;
    }
    static String title(String room){
        int i=pirateIndex(room);
        return i<0?room:PIRATE_NAMES[i][1]+" · "+room.substring(room.lastIndexOf('-')+1,room.lastIndexOf('-')+5).toUpperCase(java.util.Locale.ROOT);
    }
    String ownerIp(){return pirateIndex(room)>=0?OWNER_IP:LEGACY_OWNER_IP;}
    final String room,secret,hint;
    final boolean owner;
    Invitation(String r,String s){this(r,s,false,"");}
    Invitation(String r,String s,boolean owner){this(r,s,owner,"");}
    Invitation(String r,String s,boolean owner,String hint){room=r;secret=s;this.owner=owner;this.hint=hint;}
    String[] peers(String peer){
        if(!PUBLIC.equals(peer))return peer.isEmpty()?new String[0]:new String[]{peer};
        if(owner||hint.isEmpty())return SHARED.clone();
        String[] result=new String[SHARED.length+1];result[0]="tcp://"+hint+":11077";
        System.arraycopy(SHARED,0,result,1,SHARED.length);return result;
    }
    static Invitation parse(String value){
        String[] parts=value.trim().split(":",-1);
        boolean v1=parts.length==3&&parts[0].equals("BP1"),v2=parts.length==5&&parts[0].equals("BP2");
        if((!v1&&!v2)||!parts[1].matches("[A-Za-z0-9_-]{1,48}")||!parts[2].matches("[0-9a-fA-F]{48}")||(v2&&(!privateHint(parts[3])||!parts[4].equals("11077"))))throw new IllegalArgumentException("Некорректное приглашение BP1/BP2");
        return new Invitation(parts[1],parts[2],false,v2?parts[3]:"");
    }
    static String random(int n){
        byte[] bytes=new byte[n];new SecureRandom().nextBytes(bytes);StringBuilder b=new StringBuilder();
        for(byte v:bytes)b.append(String.format(java.util.Locale.ROOT,"%02x",v&255));return b.toString();
    }
    static Invitation create(){String slug=PIRATE_NAMES[new SecureRandom().nextInt(PIRATE_NAMES.length)][0];return new Invitation(slug+"-"+random(6),random(24),true);}
    String code(){return hint.isEmpty()?"BP1:"+room+":"+secret:"BP2:"+room+":"+secret+":"+hint+":11077";}
    static String quote(String s){return JSONObject.quote(s).replace("\\/","/");}
    String config(String nick,String peer,int mode){
        StringBuilder nodes=new StringBuilder();for(String uri:peers(peer))nodes.append("[[peer]]\nuri = ").append(quote(uri)).append("\n");
        return "instance_name = \"black-pearl-android\"\n"+
            "hostname = "+quote(nick)+"\n"+
            (owner?"dhcp = false\nipv4 = \""+ownerIp()+"\"\n":"dhcp = true\n")+
            "listeners = [\"tcp://0.0.0.0:0\",\"udp://0.0.0.0:0\"]\n"+
            "[network_identity]\nnetwork_name = "+quote(room)+"\nnetwork_secret = "+quote(secret)+"\n"+
            nodes.toString()+
            "[flags]\ndefault_protocol = \"udp\"\nbind_device = false\nno_tun = false\n"+
            "latency_first = "+(mode==1)+"\nmtu = "+(mode==2?1280:1360)+"\n";
    }
}
