package com.blackpearl.vpn;
import org.junit.Test;
import static org.junit.Assert.*;
public class InvitationTest {
    static final String BASE="pearl-test:0123456789abcdef0123456789abcdef0123456789abcdef";
    @Test public void automaticAndManual(){
        Invitation i=Invitation.parse("BP2:"+BASE+":192.168.1.10:11077");
        assertEquals("BP2:"+BASE+":192.168.1.10:11077",i.code());
        assertEquals(5,i.peers(Invitation.PUBLIC).length);
        assertEquals("tcp://192.168.1.10:11077",i.peers(Invitation.PUBLIC)[0]);
        assertArrayEquals(new String[]{"tcp://192.168.1.20:11077"},i.peers("tcp://192.168.1.20:11077"));
        assertArrayEquals(Invitation.SHARED,Invitation.parse("BP1:"+BASE).peers(Invitation.PUBLIC));
    }
    @Test public void invalidHints(){
        for(String ip:new String[]{"8.8.8.8","127.0.0.1","10.77.77.7","10.126.126.1","192.168.1.256","192.168.01.10"}){
            try { Invitation.parse("BP2:"+BASE+":"+ip+":11077");fail(ip); } catch(IllegalArgumentException expected){}
        }
        try { Invitation.parse("BP2:"+BASE+":192.168.1.10:80");fail(); } catch(IllegalArgumentException expected){}
    }
}