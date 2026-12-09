package com.blackpearl.vpn;
import android.app.*;
import android.content.*;
import android.net.VpnService;
import android.os.*;
import org.json.*;

public final class PearlVpnService extends VpnService{
    static final String START="com.blackpearl.vpn.START",STOP="com.blackpearl.vpn.STOP",ACCEPT="com.blackpearl.vpn.ACCEPT";
    static volatile boolean running=false,owner=false;
    static volatile String status="Отключено",ip="—",title="",invite="",peers="",feedback="";
    static volatile boolean feedbackError=false;
    static volatile int feedbackVersion=0;
    private HandlerThread thread;private Handler worker;private ParcelFileDescriptor tun;private boolean started=false,stopping=false;private long nextSnapshot=0;
    @Override public void onCreate(){
        super.onCreate();thread=new HandlerThread("Black Pearl Rust");thread.start();worker=new Handler(thread.getLooper());
        getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel("mesh","Black Pearl",NotificationManager.IMPORTANCE_LOW));
    }
    private Notification notification(String msg){
        PendingIntent open=PendingIntent.getActivity(this,0,new Intent(this,MainActivity.class),PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent stop=PendingIntent.getService(this,1,new Intent(this,PearlVpnService.class).setAction(STOP),PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Builder(this,"mesh").setSmallIcon(android.R.drawable.stat_sys_upload_done).setContentTitle("Чёрная жемчужина").setContentText(msg).setOngoing(true).setContentIntent(open).addAction(new Notification.Action.Builder(null,"Отключить",stop).build()).build();
    }
    @Override public int onStartCommand(Intent i,int flags,int id){
        if(i==null||STOP.equals(i.getAction())){worker.post(()->shutdown("Отключено"));return START_NOT_STICKY;}
        if(ACCEPT.equals(i.getAction())){if(running&&owner){String a=i.getStringExtra("code");worker.post(()->{if(started&&!stopping)try{int accepted=NativeBridge.accept(a);feedback="Участник добавлен · 10.77.77."+accepted;feedbackError=false;feedbackVersion++;}catch(RuntimeException e){feedback="Не удалось принять ответ: "+e.getMessage();feedbackError=true;feedbackVersion++;}});}return START_NOT_STICKY;}
        if(!START.equals(i.getAction())||running)return START_NOT_STICKY;
        String code=i.getStringExtra("code"),stun=i.getStringExtra("stun");owner=code==null||code.isEmpty();running=true;feedback="";feedbackError=false;status="Запуск ядра…";
        try{startForeground(1,notification(status));}catch(RuntimeException e){running=false;status="Не удалось запустить службу";stopSelf();return START_NOT_STICKY;}
        worker.post(()->{try{NativeBridge.start(code==null?"":code,stun==null?"":stun);started=true;worker.post(poll);}catch(RuntimeException|LinkageError e){shutdown("Ошибка ядра: "+e.getMessage());}});return START_NOT_STICKY;
    }
    private final Runnable poll=new Runnable(){public void run(){
        if(stopping||!started)return;
        try{
            NativeBridge.poll();
            long now=SystemClock.elapsedRealtime();
            if(now>=nextSnapshot){
                nextSnapshot=now+250;JSONObject s=new JSONObject(NativeBridge.snapshot());invite=s.optString("invite");title=s.optString("title");
                String address=s.isNull("ip")?"":s.optString("ip","");
                if(tun==null&&!address.isEmpty()){
                    ParcelFileDescriptor fd=new Builder().setSession("Black Pearl").setMtu(1280).addAddress(address,24).addRoute("10.77.77.0",24).addDisallowedApplication(getPackageName()).setBlocking(false).establish();
                    if(fd==null)throw new IllegalStateException("VPN-интерфейс недоступен");
                    try{NativeBridge.attach(fd.getFd());}catch(RuntimeException|LinkageError e){fd.close();throw e;}tun=fd;
                    getSystemService(NotificationManager.class).notify(1,notification("В сети · "+address));
                }
                ip=address.isEmpty()?"—":address;
                JSONArray a=s.optJSONArray("peers");StringBuilder b=new StringBuilder();int direct=0;
                if(a!=null)for(int n=0;n<a.length();n++){JSONObject peer=a.getJSONObject(n);boolean ok=peer.optBoolean("direct");if(ok)direct++;b.append(peer.optString("ip")).append(ok?" · Прямой UDP":" · Пробивание NAT…").append("\n");}
                peers=b.toString();status=(tun==null?"Ожидаем подтверждения хостом":direct==0?"VPN создан · ожидаем участников":"VPN активен · прямых каналов: "+direct)+"\n"+s.optString("note");
            }
            worker.postDelayed(this,tun==null?20:2);
        }catch(Exception|LinkageError e){shutdown("Ошибка VPN: "+e.getMessage());}
    }};
    private void shutdown(String msg){
        if(stopping)return;stopping=true;worker.removeCallbacks(poll);
        if(started)try{NativeBridge.stop();}catch(RuntimeException|LinkageError ignored){}started=false;
        if(tun!=null){try{tun.close();}catch(Exception ignored){}tun=null;}
        invite="";title="";peers="";ip="—";feedback="";feedbackError=false;status=msg;running=false;stopForeground(STOP_FOREGROUND_REMOVE);stopSelf();thread.quitSafely();
    }
    @Override public void onRevoke(){worker.post(()->shutdown("VPN разрешение отозвано"));super.onRevoke();}
    @Override public void onDestroy(){if(worker!=null)worker.post(()->shutdown("Отключено"));super.onDestroy();}
}
