package com.blackpearl.vpn;
import android.app.*;
import android.content.*;
import android.net.VpnService;
import android.os.*;
import org.json.*;
import java.util.concurrent.atomic.AtomicBoolean;

public final class PearlVpnService extends VpnService {
    static final String START="com.blackpearl.vpn.START",STOP="com.blackpearl.vpn.STOP";
    static volatile String status="Не подключено", ip="—", room="", peers="[]";
    static volatile boolean active=false, busy=false;
    static volatile long connectedAt=0;
    private static final String CHANNEL="pearl_vpn";
    private HandlerThread thread;
    private Handler worker;
    private ParcelFileDescriptor tun;
    private String currentIp="";
    private int currentPrefix=-1,mtu=1360;
    private boolean core=false,stopping=false;
    private boolean hostRole=false;
    private long started;
    private final AtomicBoolean cancelled=new AtomicBoolean();
    @Override public void onCreate(){
        super.onCreate();thread=new HandlerThread("Pearl core");thread.start();worker=new Handler(thread.getLooper());
        NotificationManager nm=getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL,"Black Pearl VPN",NotificationManager.IMPORTANCE_LOW));
    }
    private Notification notification(String text){
        PendingIntent open=PendingIntent.getActivity(this,0,new Intent(this,MainActivity.class),PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent stop=PendingIntent.getService(this,1,new Intent(this,PearlVpnService.class).setAction(STOP),PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Builder(this,CHANNEL).setSmallIcon(android.R.drawable.stat_sys_upload_done).setContentTitle("Black Pearl")
            .setContentText(text).setOngoing(true).setContentIntent(open).addAction(new Notification.Action.Builder(null,"Отключить",stop).build()).build();
    }
    @Override public int onStartCommand(Intent intent,int flags,int id){
        if(intent==null||STOP.equals(intent.getAction())){requestStop("Отключено");return START_NOT_STICKY;}
        if(!START.equals(intent.getAction())||busy||active||cancelled.get())return START_NOT_STICKY;
        try{startForeground(1,notification("Подключение…"));}catch(RuntimeException e){status="Не удалось запустить VPN-службу";stopSelf();return START_NOT_STICKY;}
        busy=true;status="Запуск сетевого ядра…";String code=intent.getStringExtra("code"),nick=intent.getStringExtra("nick"),peer=intent.getStringExtra("peer");
        int mode=intent.getIntExtra("mode",1);boolean owner=intent.getBooleanExtra("owner",false);hostRole=owner;mtu=mode==2?1280:1360;
        worker.post(()->{
            try{
                if(cancelled.get())return;
                Invitation parsed=Invitation.parse(code==null?"":code);Invitation invite=new Invitation(parsed.room,parsed.secret,owner);room=invite.room;
                NativeBridge.start(invite.config(nick==null?"Android":nick,peer==null?Invitation.PUBLIC:peer,mode));
                core=true;started=SystemClock.elapsedRealtime();worker.post(poll);
            }catch(RuntimeException|LinkageError e){shutdown("Не удалось запустить Rust VPN");}
        });
        return START_NOT_STICKY;
    }
    private final Runnable poll=new Runnable(){@Override public void run(){
        if(stopping||cancelled.get()||!core)return;
        try{
            JSONObject snap=new JSONObject(NativeBridge.snapshot());
            if(snap.optBoolean("failed")){shutdown(hostRole?"Ошибка ядра хоста. Проверьте, свободен ли TCP-порт 11077 и разрешён ли VPN.":"Ошибка ядра участника. Проверьте начальный узел и перезапустите VPN.");return;}
            String next=snap.optString("ip","");
            int prefix=snap.optInt("prefix",0);
            if(snap.optBoolean("running")&&next.matches("(?:[0-9]{1,3}\\.){3}[0-9]{1,3}")&&!next.equals("0.0.0.0")&&prefix>=8&&prefix<=30){
                if(tun==null||!next.equals(currentIp)||prefix!=currentPrefix){
                    // Only the assigned virtual subnet is routed; the VPN app itself stays on the physical network.
                    Builder b=new Builder().setSession("Black Pearl").setMtu(mtu).addAddress(next,prefix)
                        .addRoute(network(next,prefix),prefix).addDisallowedApplication(getPackageName()).setBlocking(true);
                    ParcelFileDescriptor replacement=b.establish();
                    if(replacement==null)throw new IllegalStateException("TUN unavailable");
                    try{NativeBridge.tun(replacement.getFd());}catch(RuntimeException|LinkageError e){replacement.close();throw e;}
                    if(tun!=null)tun.close();tun=replacement;currentIp=next;currentPrefix=prefix;
                }
                JSONArray list=snap.optJSONArray("peers");peers=list==null?"[]":list.toString();ip=next;
                if(!active){connectedAt=SystemClock.elapsedRealtime();getSystemService(NotificationManager.class).notify(1,notification("В сети · "+next));}
                active=true;busy=false;status=list!=null&&list.length()>0?"Виртуальная сеть активна":"В сети · ожидаем участников";
            }else if(SystemClock.elapsedRealtime()-started>120000){shutdown(hostRole?"Создатель не получил статический IPv4. Проверьте запуск ядра.":"Не найден маршрут к сети. Проверьте, что хост запущен, или задайте его физический IP:11077 как собственный начальный узел.");return;}
            else if(tun!=null){shutdown("Сетевое ядро потеряло адрес");return;}
            else{status=hostRole?"Запуск интерфейса создателя…":"Ожидание маршрута к сети и DHCP…";}
            worker.postDelayed(this,3000);
        }catch(Exception|LinkageError e){shutdown("Ошибка VPN: проверьте разрешение и настройки сети");}
    }};
    static String network(String ip,int bits){
        String[] a=ip.split("\\.");long n=0;for(String part:a){int v=Integer.parseInt(part);if(v<0||v>255)throw new IllegalArgumentException();n=(n<<8)|v;}
        n&=(0xffffffffL<<(32-bits));return ((n>>24)&255)+"."+((n>>16)&255)+"."+((n>>8)&255)+"."+(n&255);
    }
    private void requestStop(String message){
        cancelled.set(true);
        if(worker!=null)worker.post(()->shutdown(message));
    }
    private void shutdown(String message){
        if(stopping)return;stopping=true;cancelled.set(true);worker.removeCallbacks(poll);
        try{if(core)NativeBridge.stop();}catch(RuntimeException|LinkageError ignored){}
        core=false;if(tun!=null){try{tun.close();}catch(Exception ignored){}tun=null;}
        active=false;busy=false;ip="—";peers="[]";room="";connectedAt=0;status=message;
        stopForeground(STOP_FOREGROUND_REMOVE);stopSelf();thread.quitSafely();
    }
    @Override public void onRevoke(){requestStop("Разрешение VPN отозвано");super.onRevoke();}
    @Override public void onDestroy(){requestStop("Отключено");super.onDestroy();}
}
