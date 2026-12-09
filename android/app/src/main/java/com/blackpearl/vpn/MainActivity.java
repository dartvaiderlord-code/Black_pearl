package com.blackpearl.vpn;
import android.app.*;
import android.content.*;
import android.net.VpnService;
import android.os.*;
import android.Manifest;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.view.*;
import android.widget.*;

public final class MainActivity extends Activity{
    private static final int BG=0xff12161d,CARD=0xff202630,TEXT=0xffeef3f6,MUTED=0xffa4b0ba,ACCENT=0xff89d8c6;
    private LinearLayout root,setup,active,acceptBox;private TextView title,status,ip,peers;private EditText code,stun,answer;private Button copy;private String pendingCode,pendingStun;
    private final Handler handler=new Handler(Looper.getMainLooper());
    private int dp(int v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private GradientDrawable bg(int color){GradientDrawable d=new GradientDrawable();d.setColor(color);d.setCornerRadius(dp(12));return d;}
    private void add(LinearLayout p,View v,int gap){LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.topMargin=dp(gap);p.addView(v,lp);}
    private LinearLayout card(LinearLayout p){LinearLayout l=new LinearLayout(this);l.setOrientation(1);l.setPadding(dp(16),dp(12),dp(16),dp(12));l.setBackground(bg(CARD));add(p,l,12);return l;}
    private TextView text(LinearLayout p,String s,int size,int color){TextView t=new TextView(this);t.setText(s);t.setTextSize(size);t.setTextColor(color);add(p,t,4);return t;}
    private EditText edit(LinearLayout p,String hint,boolean multi){EditText e=new EditText(this);e.setHint(hint);e.setTextColor(TEXT);e.setHintTextColor(MUTED);e.setBackground(bg(BG));e.setPadding(dp(12),dp(10),dp(12),dp(10));if(multi){e.setMinLines(3);e.setMaxLines(5);}else e.setSingleLine(true);add(p,e,8);return e;}
    private Button button(LinearLayout p,String label,boolean primary,Runnable click){Button b=new Button(this);b.setAllCaps(false);b.setText(label);b.setTextColor(primary?BG:TEXT);b.setBackground(bg(primary?ACCENT:0xff343e49));b.setMinHeight(dp(48));b.setOnClickListener(v->click.run());add(p,b,8);return b;}
    @Override public void onCreate(Bundle state){
        super.onCreate(state);getWindow().setStatusBarColor(BG);getWindow().setNavigationBarColor(BG);getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setBackgroundColor(BG);root=new LinearLayout(this);root.setOrientation(1);root.setPadding(dp(16),dp(16),dp(16),dp(24));scroll.addView(root);setContentView(scroll);root.setFocusableInTouchMode(true);root.requestFocus();
        text(root,"Чёрная жемчужина",26,TEXT).setTypeface(null,Typeface.BOLD);text(root,"0.7.1  /  DIRECT MESH",12,ACCENT);
        LinearLayout info=card(root);title=text(info,"Сеть не выбрана",18,TEXT);status=text(info,"Отключено",15,MUTED);ip=text(info,"—",26,ACCENT);ip.setTextIsSelectable(true);
        setup=card(root);text(setup,"STUN (необязательно)",14,MUTED);stun=edit(setup,"stun.l.google.com:19302",false);
        text(setup,"Для интернета укажите STUN; пустое поле — без внешних служб.",13,MUTED);
        button(setup,"Создать сеть",true,()->start(true));code=edit(setup,"Приглашение хоста BPM1",true);button(setup,"Присоединиться",false,()->start(false));
        active=card(root);copy=button(active,"Скопировать приглашение",true,()->{
            String value=PearlVpnService.invite;if(value.isEmpty())return;
            android.content.ClipboardManager cm=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);cm.setPrimaryClip(ClipData.newPlainText("Black Pearl invitation",value));toast(PearlVpnService.owner?"Передайте клиенту":"Передайте ответ хосту");
        });
        acceptBox=card(active);text(acceptBox,"Ответное приглашение клиента",14,MUTED);answer=edit(acceptBox,"BPM1:…",true);
        button(acceptBox,"Принять клиента",false,()->{String a=answer.getText().toString().trim();if(a.isEmpty()){toast("Вставьте ответ");return;}startService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.ACCEPT).putExtra("code",a));answer.setText("");});
        text(active,"Участники",18,TEXT);peers=text(active,"Ожидаем участников",15,MUTED);button(active,"Отключиться",false,()->startService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.STOP)));
        text(root,"Только прямые соединения UDP. Хост синхронизирует клиентов, не ретранслирует трафик.",13,MUTED);refresh();
    }
    private void toast(String s){Toast.makeText(this,s,Toast.LENGTH_SHORT).show();}
    private void start(boolean host){
        if(PearlVpnService.running)return;String c=host?"":code.getText().toString().trim();
        if(!host&&!c.startsWith("BPM1:")){toast("Нужно приглашение новой версии BPM1");return;}
        pendingCode=c;pendingStun=stun.getText().toString().trim();Intent permission=VpnService.prepare(this);if(permission!=null)startActivityForResult(permission,17);else launch();
    }
    private void launch(){
        if(pendingCode==null)return;
        startForegroundService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.START).putExtra("code",pendingCode).putExtra("stun",pendingStun));pendingCode=null;
        if(Build.VERSION.SDK_INT>=33&&checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS},18);
    }
    @Override protected void onActivityResult(int req,int res,Intent data){super.onActivityResult(req,res,data);if(req==17){if(res==RESULT_OK)launch();else{pendingCode=null;toast("Нет разрешения VPN");}}}
    private void refresh(){boolean run=PearlVpnService.running;setup.setVisibility(run?View.GONE:View.VISIBLE);active.setVisibility(run?View.VISIBLE:View.GONE);acceptBox.setVisibility(PearlVpnService.owner?View.VISIBLE:View.GONE);copy.setEnabled(!PearlVpnService.invite.isEmpty());copy.setText(PearlVpnService.owner?"Скопировать приглашение":"Скопировать ответ хосту");title.setText(PearlVpnService.title.isEmpty()?"Сеть не выбрана":PearlVpnService.title);status.setText(PearlVpnService.status);ip.setText(PearlVpnService.ip);peers.setText(PearlVpnService.peers.isEmpty()?"Ожидаем участников":PearlVpnService.peers);}
    private final Runnable update=new Runnable(){public void run(){refresh();handler.postDelayed(this,300);}};
    @Override protected void onResume(){super.onResume();handler.post(update);}
    @Override protected void onPause(){handler.removeCallbacks(update);super.onPause();}
}
