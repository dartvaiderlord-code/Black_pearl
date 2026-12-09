package com.blackpearl.vpn;
import android.Manifest;
import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.VpnService;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.LinkProperties;
import android.net.RouteInfo;
import java.net.Inet4Address;
import android.os.*;
import android.text.InputType;
import android.view.*;
import android.widget.*;
import org.json.*;

public final class MainActivity extends Activity {
    private static final int REQUEST_VPN=17,REQUEST_NOTIFICATIONS=18;
    private static final int BG=0xff12161d,CARD=0xff202630,TEXT=0xffeef3f6,MUTED=0xffa4b0ba,ACCENT=0xff89d8c6;
    private Invitation invite;
    private EditText name,code,bootstrap;
    private Spinner mode;
    private TextView status,ip,room,peerList;
    private Button connect,create,join,copy,hotspot;
    private CheckBox custom;
    private LinearLayout root;
    private Handler handler=new Handler(Looper.getMainLooper());
    private String pendingCode,pendingNick,pendingPeer;
    private int pendingMode;
    private boolean pendingOwner;
    private int dp(float v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private GradientDrawable rounded(int color,int rad){GradientDrawable d=new GradientDrawable();d.setColor(color);d.setCornerRadius(dp(rad));return d;}
    private TextView text(String value,int size,int color){TextView t=new TextView(this);t.setText(value);t.setTextColor(color);t.setTextSize(size);return t;}
    private void add(LinearLayout parent,View view,int top){
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.topMargin=dp(top);parent.addView(view,lp);
    }
    private LinearLayout card(String title){
        LinearLayout box=new LinearLayout(this);box.setOrientation(1);box.setPadding(dp(16),dp(16),dp(16),dp(16));box.setBackground(rounded(CARD,16));add(root,box,12);
        if(!title.isEmpty()){TextView t=text(title,18,TEXT);t.setTypeface(null,Typeface.BOLD);add(box,t,0);}return box;
    }
    private Button button(LinearLayout parent,String label,boolean primary,Runnable action){
        Button b=new Button(this);b.setText(label);b.setAllCaps(false);b.setTextSize(15);b.setMinHeight(dp(48));b.setTextColor(primary?BG:TEXT);
        b.setBackground(rounded(primary?ACCENT:0xff343e49,12));b.setOnClickListener(v->action.run());add(parent,b,8);return b;
    }
    private EditText edit(LinearLayout parent,String hint,String value,boolean secret){
        EditText e=new EditText(this);e.setSingleLine(true);e.setTextColor(TEXT);e.setHintTextColor(MUTED);e.setHint(hint);e.setText(value);e.setTextSize(16);e.setPadding(dp(12),dp(10),dp(12),dp(10));e.setBackground(rounded(BG,10));
        if(secret)e.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        add(parent,e,8);return e;
    }
    @Override public void onCreate(Bundle state){
        super.onCreate(state);getWindow().setStatusBarColor(BG);getWindow().setNavigationBarColor(BG);getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setBackgroundColor(BG);root=new LinearLayout(this);root.setOrientation(1);root.setPadding(dp(16),dp(18),dp(16),dp(24));scroll.addView(root);setContentView(scroll);
        root.setFocusableInTouchMode(true);root.requestFocus();
        TextView heading=text("Чёрная жемчужина",26,TEXT);heading.setTypeface(null,Typeface.BOLD);add(root,heading,0);add(root,text("PRIVATE MESH  /  0.5.4 ANDROID ALPHA",12,ACCENT),2);
        LinearLayout connection=card("");status=text("Не подключено",18,ACCENT);add(connection,status,0);room=text("Сеть не выбрана",13,MUTED);add(connection,room,8);add(connection,text("Ваш виртуальный IPv4",13,MUTED),12);
        ip=text("—",28,TEXT);ip.setTypeface(Typeface.MONOSPACE);ip.setTextIsSelectable(true);add(connection,ip,3);
        connect=button(connection,"Подключиться",true,this::toggle);
        LinearLayout network=card("Сеть");
        name=edit(network,"Имя устройства",android.os.Build.MODEL,false);name.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(32)});
        create=button(network,"Создать сеть",false,()->{invite=Invitation.create();code.setText("");refresh();toast("Сеть создана. Нажмите Подключиться.");});
        code=edit(network,"Приглашение BP1:…","",true);
        join=button(network,"Принять приглашение",false,()->{try{Invitation incoming=Invitation.parse(code.getText().toString());if(invite==null||!invite.code().equals(incoming.code()))invite=incoming;code.setText("");refresh();toast("Приглашение принято");}catch(IllegalArgumentException e){toast(e.getMessage());}});
        copy=button(network,"Копировать приглашение",false,()->{if(invite!=null){android.content.ClipboardManager cm=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);ClipData clip=ClipData.newPlainText("Black Pearl invitation",invite.code());if(Build.VERSION.SDK_INT>=33){PersistableBundle meta=new PersistableBundle();meta.putBoolean("android.content.extra.IS_SENSITIVE",true);clip.getDescription().setExtras(meta);}cm.setPrimaryClip(clip);toast("Передайте код только доверенным участникам");}});
        LinearLayout participants=card("Участники");peerList=text("Других участников пока нет",15,MUTED);peerList.setTextIsSelectable(true);add(participants,peerList,8);
        LinearLayout prefs=card("Настройки сети");add(prefs,text("Производительность",14,MUTED),8);
        mode=new Spinner(this);ArrayAdapter<String> adapter=new ArrayAdapter<>(this,android.R.layout.simple_spinner_dropdown_item,new String[]{"Максимальная скорость","Минимальная задержка","Стабильный"});mode.setAdapter(adapter);mode.setSelection(1);add(prefs,mode,4);
        custom=new CheckBox(this);custom.setText("Собственный начальный узел");custom.setTextColor(TEXT);add(prefs,custom,8);
        bootstrap=edit(prefs,"tcp://192.168.1.10:11077","",false);bootstrap.setVisibility(View.GONE);custom.setOnCheckedChangeListener((b,on)->bootstrap.setVisibility(on?View.VISIBLE:View.GONE));
        hotspot=button(prefs,"Использовать адрес точки доступа",false,this::useWifiGateway);
        add(prefs,text("Телефон-хост: включите точку доступа, создайте сеть, отметьте собственный начальный узел и оставьте поле пустым. Порт хоста — TCP 11077.\nТелефон-участник: подключитесь к Wi-Fi хоста, примите приглашение и нажмите «Использовать адрес точки доступа». Затем подключитесь к VPN. Для обычного роутера или ПК укажите физический адрес хоста вручную.",13,MUTED),8);
        add(prefs,text("Обычный интернет не перенаправляется. VPN работает в фоне, пока включена служба. Приглашения этой версии не сохраняются после завершения приложения.",13,MUTED),12);
        refresh();
    }
    private void useWifiGateway(){
        if(invite==null||invite.owner){toast("Сначала примите приглашение от телефона-хоста");return;}
        ConnectivityManager cm=(ConnectivityManager)getSystemService(CONNECTIVITY_SERVICE);
        if(cm!=null){
            try{
                for(Network net:cm.getAllNetworks()){
                    NetworkCapabilities caps=cm.getNetworkCapabilities(net);
                    if(caps==null||!caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)||caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN))continue;
                    LinkProperties lp=cm.getLinkProperties(net);
                    if(lp==null)continue;
                    for(RouteInfo route:lp.getRoutes()){
                        if(route.isDefaultRoute()&&route.getGateway() instanceof Inet4Address){
                            String address=route.getGateway().getHostAddress();
                            if(address==null||route.getGateway().isAnyLocalAddress()||route.getGateway().isLoopbackAddress())continue;
                            custom.setChecked(true);
                            bootstrap.setText("tcp://"+address+":"+Invitation.DIRECT_PORT);
                            toast("Начальный узел: "+address);
                            return;
                        }
                    }
                }
            }catch(RuntimeException ignored){}
        }
        toast("Адрес шлюза Wi-Fi не найден. Введите его вручную в поле узла.");
    }
    private void toast(String msg){Toast.makeText(this,msg,Toast.LENGTH_SHORT).show();}
    private void toggle(){
        if(PearlVpnService.active||PearlVpnService.busy){startService(new Intent(this,PearlVpnService.class).setAction(PearlVpnService.STOP));return;}
        if(invite==null){toast("Создайте сеть или примите приглашение");return;}
        String nick=name.getText().toString().trim();if(nick.isEmpty()||nick.chars().anyMatch(Character::isISOControl)){toast("Введите корректное имя");return;}
        String peer=custom.isChecked()?bootstrap.getText().toString().trim():Invitation.PUBLIC;
        if(peer.isEmpty()&&!invite.owner){toast("Укажите физический адрес хоста или используйте публичный узел");return;}
        if(!peer.isEmpty()&&!peer.matches("(tcp|udp)://[^\\s\\p{Cntrl}]+")){toast("Укажите tcp:// или udp://");return;}
        pendingCode=invite.code();pendingNick=nick;pendingPeer=peer;pendingMode=mode.getSelectedItemPosition();pendingOwner=invite.owner;
        Intent permission=VpnService.prepare(this);if(permission!=null)startActivityForResult(permission,REQUEST_VPN);else launch();
    }
    private void launch(){
        if(pendingCode==null)return;
        Intent i=new Intent(this,PearlVpnService.class).setAction(PearlVpnService.START).putExtra("code",pendingCode).putExtra("nick",pendingNick).putExtra("peer",pendingPeer).putExtra("mode",pendingMode).putExtra("owner",pendingOwner);
        pendingCode=null;startForegroundService(i);
        if(Build.VERSION.SDK_INT>=33&&checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS},REQUEST_NOTIFICATIONS);
    }
    @Override protected void onActivityResult(int request,int result,Intent data){
        super.onActivityResult(request,result,data);
        if(request==REQUEST_VPN){if(result==RESULT_OK)launch();else{pendingCode=null;toast("Разрешение VPN не предоставлено");}}
    }
    private void refresh(){
        boolean running=PearlVpnService.active||PearlVpnService.busy;
        status.setText(PearlVpnService.status);ip.setText(PearlVpnService.ip);
        room.setText(!PearlVpnService.room.isEmpty()?Invitation.title(PearlVpnService.room):invite==null?"Сеть не выбрана":Invitation.title(invite.room)+(invite.owner?" · Создатель":" · Участник"));
        connect.setText(running?"Отключиться":"Подключиться");create.setEnabled(!running);join.setEnabled(!running);code.setEnabled(!running);name.setEnabled(!running);mode.setEnabled(!running);custom.setEnabled(!running);bootstrap.setEnabled(!running);copy.setEnabled(invite!=null);hotspot.setEnabled(!running&&invite!=null&&!invite.owner);
        try{JSONArray a=new JSONArray(PearlVpnService.peers);StringBuilder out=new StringBuilder();
            for(int j=0;j<a.length();j++){JSONObject p=a.getJSONObject(j);int cost=p.optInt("cost",0);out.append(p.optString("name","Участник")).append("  ·  ").append(p.optString("ip")).append("\n").append(cost==1?"Прямой маршрут":cost>1?"Через узел":"Маршрут неизвестен").append("\n\n");}
            peerList.setText(out.length()==0?"Других участников пока нет":out.toString().trim());
        }catch(JSONException ignored){peerList.setText("Нет данных");}
    }
    private final Runnable update=new Runnable(){public void run(){refresh();handler.postDelayed(this,1000);}};
    @Override protected void onResume(){super.onResume();handler.post(update);}
    @Override protected void onPause(){handler.removeCallbacks(update);super.onPause();}
}
