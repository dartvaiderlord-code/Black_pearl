package com.blackpearl.vpn;

import android.app.*;
import android.content.*;
import android.content.res.ColorStateList;
import android.net.VpnService;
import android.os.*;
import android.Manifest;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.text.InputType;
import android.view.*;
import android.widget.*;

public final class MainActivity extends Activity{
    private static final String DEFAULT_STUN="stun.l.google.com:19302";
    private int BG,CARD,TEXT,MUTED,ACCENT,SECONDARY,OUTLINE,ERROR;
    private boolean light=false,settingsOpen=false,joinOpen=false,copied=false,accepting=false,lastRun=false;
    private int lastFeedbackVersion=0;
    private LinearLayout root,setup,active,acceptBox,joinBox,settingsBox,stunBox,peerRows;
    private TextView title,status,ip,role,count,state,feedback,step2,connectionNote,setupFeedback;
    private EditText code,stun,answer;private Button copy,share,copyIp,acceptButton,joinToggle,settingsButton;
    private Switch useStun;
    private String pendingCode,pendingStun,lastPeers="",lastInvite="";
    private final Handler handler=new Handler(Looper.getMainLooper());
    private int dp(int v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private void palette(){
        BG=light?0xffedf2f2:0xff12171e;CARD=light?0xffffffff:0xff1c232c;
        TEXT=light?0xff17262c:0xffeef3f6;MUTED=light?0xff50626b:0xffa9b6bf;
        ACCENT=light?0xff17715f:0xff89d8c6;SECONDARY=light?0xffe1ece9:0xff2b3742;
        OUTLINE=light?0xffd5e0de:0xff35414c;ERROR=light?0xffa52735:0xffffa0a5;
    }
    private GradientDrawable shape(int color,int radius){GradientDrawable d=new GradientDrawable();d.setColor(color);d.setCornerRadius(dp(radius));return d;}
    private GradientDrawable outline(int color,int radius){GradientDrawable d=shape(color,radius);d.setStroke(dp(1),OUTLINE);return d;}
    private void add(LinearLayout p,View v,int gap){LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.topMargin=dp(gap);p.addView(v,lp);}
    private LinearLayout column(){LinearLayout l=new LinearLayout(this);l.setOrientation(LinearLayout.VERTICAL);return l;}
    private LinearLayout row(LinearLayout p,int gap){LinearLayout l=new LinearLayout(this);l.setOrientation(LinearLayout.HORIZONTAL);l.setGravity(Gravity.CENTER_VERTICAL);add(p,l,gap);return l;}
    private LinearLayout card(LinearLayout p){LinearLayout l=column();l.setPadding(dp(16),dp(15),dp(16),dp(15));l.setBackground(outline(CARD,16));add(p,l,12);return l;}
    private TextView label(String s,int size,int color,boolean bold){TextView t=new TextView(this);t.setText(s);t.setTextSize(size);t.setTextColor(color);t.setIncludeFontPadding(false);t.setLineSpacing(dp(3),1f);if(bold)t.setTypeface(null,Typeface.BOLD);return t;}
    private TextView text(LinearLayout p,String s,int size,int color,boolean bold,int gap){TextView t=label(s,size,color,bold);add(p,t,gap);return t;}
    private void divider(LinearLayout p){View v=new View(this);v.setBackgroundColor(OUTLINE);LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,dp(1));lp.topMargin=dp(12);lp.bottomMargin=dp(10);p.addView(v,lp);}
    private EditText edit(LinearLayout p,String hint,boolean multi){
        EditText e=new EditText(this);e.setHint(hint);e.setTextColor(TEXT);e.setHintTextColor(MUTED);
        e.setTextSize(14);e.setBackground(outline(BG,10));e.setPadding(dp(12),dp(11),dp(12),dp(11));
        e.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS|(multi?InputType.TYPE_TEXT_FLAG_MULTI_LINE:0));
        if(multi){e.setGravity(Gravity.TOP);e.setMinLines(3);e.setMaxLines(5);}else e.setSingleLine(true);
        add(p,e,9);return e;
    }
    private Button makeButton(String label,boolean primary,Runnable click){
        Button b=new Button(this);b.setAllCaps(false);b.setText(label);b.setTextSize(14);b.setTypeface(null,Typeface.BOLD);
        b.setTextColor(primary?(light?0xffffffff:0xff122820):TEXT);
        b.setBackground(new RippleDrawable(ColorStateList.valueOf(light?0x19000000:0x24ffffff),shape(primary?ACCENT:SECONDARY,11),null));
        b.setPadding(dp(12),dp(10),dp(12),dp(10));b.setMinHeight(dp(48));b.setMinimumHeight(dp(48));
        b.setStateListAnimator(null);b.setOnClickListener(v->click.run());return b;
    }
    private Button button(LinearLayout p,String label,boolean primary,Runnable click){Button b=makeButton(label,primary,click);add(p,b,8);return b;}
    private Button half(LinearLayout p,String label,boolean primary,Runnable click,boolean first){
        Button b=makeButton(label,primary,click);LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);if(!first)lp.leftMargin=dp(8);p.addView(b,lp);return b;
    }
    private void set(TextView v,String s){if(!v.getText().toString().equals(s))v.setText(s);}
    private void visible(View v,boolean on){int next=on?View.VISIBLE:View.GONE;if(v.getVisibility()!=next)v.setVisibility(next);}
    private android.content.SharedPreferences prefs(){return getSharedPreferences("appearance",MODE_PRIVATE);}
    @Override public void onCreate(Bundle saved){
        super.onCreate(saved);light=prefs().getBoolean("light",false);
        if(saved!=null){pendingCode=saved.getString("pendingCode");pendingStun=saved.getString("pendingStun");joinOpen=saved.getBoolean("join");settingsOpen=saved.getBoolean("settings");}
        build(saved==null?"":saved.getString("code",""),saved==null?"":saved.getString("answer",""));
    }
    private void build(String draft,String reply){
        palette();getWindow().setStatusBarColor(BG);getWindow().setNavigationBarColor(BG);
        getWindow().getDecorView().setSystemUiVisibility(light?(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR):0);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setBackgroundColor(BG);
        root=column();root.setPadding(dp(16),dp(17),dp(16),dp(24));scroll.addView(root);setContentView(scroll);root.setFocusableInTouchMode(true);root.requestFocus();
        LinearLayout header=row(root,0);LinearLayout brand=column();
        header.addView(brand,new LinearLayout.LayoutParams(0,-2,1));
        text(brand,"Чёрная жемчужина",24,TEXT,true,0);text(brand,"DIRECT MESH",10,ACCENT,true,5);
        settingsButton=makeButton("Настройки",false,()->{settingsOpen=!settingsOpen;refresh();});header.addView(settingsButton,new LinearLayout.LayoutParams(-2,-2));
        settingsBox=card(root);text(settingsBox,"Настройки",19,TEXT,true,0);
        Switch theme=new Switch(this);theme.setText("Светлая тема");theme.setTextColor(TEXT);theme.setChecked(light);add(settingsBox,theme,8);
        theme.setOnCheckedChangeListener((b,on)->{String c=code.getText().toString(),a=answer.getText().toString();light=on;prefs().edit().putBoolean("light",on).apply();build(c,a);});
        divider(settingsBox);text(settingsBox,"Подключение через интернет",15,TEXT,true,0);
        useStun=new Switch(this);useStun.setText("Определять внешний адрес (STUN)");useStun.setTextColor(TEXT);useStun.setTextSize(14);useStun.setChecked(prefs().getBoolean("useStun",false));add(settingsBox,useStun,10);
        stunBox=column();add(settingsBox,stunBox,0);stun=edit(stunBox,"host:port",false);stun.setText(prefs().getString("stun",DEFAULT_STUN));
        text(stunBox,"STUN определяет внешний адрес, но не передаёт VPN-трафик.",13,MUTED,false,8);
        useStun.setOnCheckedChangeListener((b,on)->{prefs().edit().putBoolean("useStun",on).apply();visible(stunBox,on);refresh();});
        text(settingsBox,"Без STUN внешние службы не используются. Настройки сети меняются до подключения.",13,MUTED,false,9);
        text(settingsBox,"Версия 0.8.0",12,MUTED,false,10);
        setup=card(root);text(setup,"С чего начнём?",21,TEXT,true,0);
        text(setup,"Создайте приватную сеть для друзей или подключитесь по приглашению.",14,MUTED,false,7);
        button(setup,"Создать сеть",true,()->start(true));
        joinToggle=button(setup,"Присоединиться к сети",false,()->{joinOpen=!joinOpen;refresh();});
        joinBox=column();add(setup,joinBox,7);text(joinBox,"Приглашение от создателя",15,TEXT,true,0);
        code=edit(joinBox,"Вставьте код BPM1…",true);code.setText(draft);
        button(joinBox,"Вставить из буфера",false,()->paste(code));
        button(joinBox,"Принять приглашение",true,()->start(false));
        setupFeedback=text(setup,"",13,ERROR,false,9);
        active=column();add(root,active,0);
        LinearLayout info=card(active);LinearLayout line=row(info,0);
        state=label("●  Подключение",13,ACCENT,true);line.addView(state,new LinearLayout.LayoutParams(0,-2,1));role=label("",12,MUTED,false);line.addView(role);
        title=text(info,"Подготовка сети",22,TEXT,true,10);text(info,"Ваш виртуальный IP",12,MUTED,false,12);
        ip=text(info,"—",29,ACCENT,true,5);ip.setTypeface(Typeface.MONOSPACE,Typeface.BOLD);ip.setTextIsSelectable(true);
        copyIp=button(info,"Копировать IP",false,()->{String value=PearlVpnService.ip;if(!value.equals("—"))clipboard(value,"IP скопирован");});
        count=text(info,"Прямые соединения: 0",14,MUTED,false,9);
        LinearLayout invitation=card(active);text(invitation,"Приглашение",19,TEXT,true,0);
        connectionNote=text(invitation,"",14,MUTED,false,7);
        LinearLayout actions=row(invitation,5);
        copy=half(actions,"Копировать",true,()->{String value=PearlVpnService.invite;if(value.isEmpty())return;clipboard(value,PearlVpnService.owner?"Приглашение скопировано":"Ответ скопирован");copied=true;refresh();},true);
        share=half(actions,"Поделиться",false,()->{String value=PearlVpnService.invite;if(value.isEmpty())return;Intent i=new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT,value);startActivity(Intent.createChooser(i,PearlVpnService.owner?"Пригласить друга":"Отправить ответ создателю"));},false);
        acceptBox=column();add(invitation,acceptBox,0);divider(acceptBox);text(acceptBox,"2. Примите ответ друга",16,TEXT,true,0);
        text(acceptBox,"Друг пришлёт ответное приглашение после входа в сеть.",13,MUTED,false,6);
        answer=edit(acceptBox,"Ответное приглашение BPM1…",true);answer.setText(reply);
        button(acceptBox,"Вставить из буфера",false,()->paste(answer));
        acceptButton=button(acceptBox,"Добавить участника",true,()->{
            String a=answer.getText().toString().trim();if(!a.startsWith("BPM1:")){toast("Вставьте ответное приглашение BPM1");return;}
            accepting=true;lastFeedbackVersion=PearlVpnService.feedbackVersion;refresh();
            startService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.ACCEPT).putExtra("code",a));
        });
        step2=text(invitation,"",14,MUTED,false,12);
        feedback=text(invitation,"",14,ACCENT,false,9);
        LinearLayout participants=card(active);text(participants,"Участники",19,TEXT,true,0);
        peerRows=column();add(participants,peerRows,6);lastPeers="\u0000";
        button(active,"Отключиться",false,()->startService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.STOP)));
        status=text(active,"",12,MUTED,false,9);
        text(root,"Прямой UDP · без ретрансляторов",12,MUTED,false,15);
        refresh();
    }
    private void clipboard(String value,String message){
        android.content.ClipboardManager cm=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);
        cm.setPrimaryClip(ClipData.newPlainText("Black Pearl",value));toast(message);
    }
    private void paste(EditText edit){
        android.content.ClipboardManager cm=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);
        ClipData data=cm.getPrimaryClip();if(data==null||data.getItemCount()==0){toast("Буфер обмена пуст");return;}
        CharSequence v=data.getItemAt(0).coerceToText(this);if(v!=null){edit.setText(v.toString().trim());edit.setSelection(edit.length());}
    }
    private void toast(String s){Toast.makeText(this,s,Toast.LENGTH_SHORT).show();}
    private void start(boolean host){
        if(PearlVpnService.running)return;
        String c=host?"":code.getText().toString().trim();
        if(!host&&!c.startsWith("BPM1:")){toast("Нужно приглашение BPM1 от создателя");return;}
        String st=useStun.isChecked()?stun.getText().toString().trim():"";
        if(useStun.isChecked()&&st.isEmpty()){settingsOpen=true;refresh();toast("Укажите адрес STUN или отключите его");return;}
        prefs().edit().putString("stun",stun.getText().toString().trim()).apply();
        pendingCode=c;pendingStun=st;settingsOpen=false;
        Intent permission=VpnService.prepare(this);if(permission!=null)startActivityForResult(permission,17);else launch();
    }
    private void launch(){
        if(pendingCode==null)return;
        startForegroundService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.START).putExtra("code",pendingCode).putExtra("stun",pendingStun));pendingCode=null;
        if(Build.VERSION.SDK_INT>=33&&checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS},18);
    }
    @Override protected void onActivityResult(int req,int res,Intent data){super.onActivityResult(req,res,data);if(req==17){if(res==RESULT_OK)launch();else{pendingCode=null;toast("Нет разрешения VPN");}}}
    @Override protected void onSaveInstanceState(Bundle out){
        super.onSaveInstanceState(out);out.putString("pendingCode",pendingCode);out.putString("pendingStun",pendingStun);out.putBoolean("join",joinOpen);out.putBoolean("settings",settingsOpen);out.putString("code",code.getText().toString());out.putString("answer",answer.getText().toString());
    }
    private void updatePeers(String raw){
        if(lastPeers.equals(raw))return;lastPeers=raw;peerRows.removeAllViews();
        if(raw.trim().isEmpty()){text(peerRows,"Пока никого нет. Пригласите друга.",14,MUTED,false,7);return;}
        int i=0;
        for(String line:raw.split("\n")){
            if(line.trim().isEmpty())continue;if(i++>0)divider(peerRows);
            String[] parts=line.split(" · ",2);String addr=parts[0];boolean direct=parts.length>1&&parts[1].equals("Прямой UDP");
            LinearLayout item=row(peerRows,4);TextView dot=label("●",14,direct?ACCENT:MUTED,true);item.addView(dot);
            LinearLayout details=column();LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);lp.leftMargin=dp(10);item.addView(details,lp);
            text(details,addr,16,TEXT,true,0);text(details,direct?"Прямое соединение":"Устанавливаем соединение…",12,MUTED,false,5);
            Button b=makeButton("IP",false,()->clipboard(addr,"IP скопирован"));b.setContentDescription("Скопировать IP "+addr);item.addView(b,new LinearLayout.LayoutParams(-2,-2));
        }
    }
    private void refresh(){
        boolean run=PearlVpnService.running,host=PearlVpnService.owner,connected=!PearlVpnService.ip.equals("—");
        if(!run&&lastRun){copied=false;accepting=false;answer.setText("");}lastRun=run;
        if(!lastInvite.equals(PearlVpnService.invite)){lastInvite=PearlVpnService.invite;copied=false;}
        if(accepting&&lastFeedbackVersion!=PearlVpnService.feedbackVersion){accepting=false;if(!PearlVpnService.feedbackError)answer.setText("");}
        visible(settingsBox,settingsOpen);set(settingsButton,settingsOpen?"Закрыть":"Настройки");
        useStun.setEnabled(!run);stun.setEnabled(!run);visible(stunBox,useStun.isChecked());
        visible(setup,!run);visible(joinBox,joinOpen);set(joinToggle,joinOpen?"Скрыть приглашение":"Присоединиться к сети");
        String message=PearlVpnService.status;
        visible(setupFeedback,!run&&!message.equals("Отключено"));set(setupFeedback,message);
        visible(active,run);visible(acceptBox,host);visible(step2,!host);visible(copyIp,connected);
        set(state,connected?"●  Сеть активна":"●  Подключение");state.setTextColor(connected?ACCENT:MUTED);
        set(role,host?"Создатель":"Участник");set(title,PearlVpnService.title.isEmpty()?"Подготовка сети":PearlVpnService.title);set(ip,PearlVpnService.ip);
        set(connectionNote,host?"1. Отправьте приглашение другу.":"1. Отправьте ответное приглашение создателю.");
        set(copy,copied?"Скопировано":host?"Копировать":"Копировать ответ");copy.setEnabled(!lastInvite.isEmpty());share.setEnabled(!lastInvite.isEmpty());
        acceptButton.setEnabled(!accepting&&!lastInvite.isEmpty());answer.setEnabled(!accepting);set(acceptButton,accepting?"Принимаем…":"Добавить участника");
        set(step2,connected?"2. Подключение принято. Другие участники появятся автоматически.":"2. Ожидаем подтверждения создателя. Оставьте приложение открытым.");
        set(feedback,PearlVpnService.feedback);feedback.setTextColor(PearlVpnService.feedbackError?ERROR:ACCENT);visible(feedback,!PearlVpnService.feedback.isEmpty());
        int all=0,direct=0;String raw=PearlVpnService.peers;for(String l:raw.split("\n")){if(!l.trim().isEmpty()){all++;if(l.contains("Прямой UDP"))direct++;}}
        set(count,"Прямые соединения: "+direct+" из "+all);set(status,message);updatePeers(raw);
    }
    private final Runnable update=new Runnable(){public void run(){refresh();handler.postDelayed(this,300);}};
    @Override protected void onResume(){super.onResume();handler.removeCallbacks(update);handler.post(update);}
    @Override protected void onPause(){handler.removeCallbacks(update);if(stun!=null)prefs().edit().putString("stun",stun.getText().toString().trim()).apply();super.onPause();}
}
