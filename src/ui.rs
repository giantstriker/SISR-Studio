slint::slint! {
#[edition = "1.19"]
export struct SignalMore { hidden-count:int, held:string, recent:string }
export struct SignalChip { offset:int, size:int, label:string, held:bool, mouse:bool, preview:bool, keyboard:bool }
export struct Mapping { source:string, trigger:string, output:string }
export struct Tile {
    x:int, y:int, w:int, h:int, radius:int, align:int, font:int, bold:bool,
    bg:color, ink:color, edge:color, label:string, action:string, icon:bool, clock:bool, verbatim:bool,
    pad:int, kind:int, lane:int, seq:int, photo:image, selected-part:int,
}
// Drag positions are snapped to the same column boundaries used for the drop.
// The natural width is never animated, even when a chip is partly clipped.
export struct MacroPiece {
    x:int, y:int, w:int, label:string, bg:color, ink:color, edge:color,
    clock:bool, moving:bool, lead:bool,
}
component ClockFace inherits Rectangle {
    in property<color> ink;
    width:13px; height:13px; border-radius:7px; border-width:1.3px; border-color:root.ink;
    Path {
        width:100%; height:100%; viewbox-width:13; viewbox-height:13;
        stroke:root.ink; stroke-width:1.3px;
        commands:"M6.5 2.8 L6.5 6.5 L9.4 8.1";
    }
}
// One control covers the entire disk. Geometry is expressed in a 100x100
// viewbox: radius 26 for the click, 29..48 for the annulus.
component StickDial inherits Rectangle {
    in property<float> dx;
    in property<float> dy;
    in property<int> button;
    in property<int> selected-part;
    in property<int> hover-part;
    in property<bool> mouse-down;
    in property<[bool]> keys;
    private property<bool> displaced: dx!=0 || dy!=0;
    pure function active(part: int) -> bool {
        let key = part==0 ? button : (button==7 ? 17 : 21) + part;
        return key>=0 && key<keys.length && keys[key];
    }
    pure function surface(part: int) -> color {
        if (active(part)) { return #12a7fb; }
        if (hover-part==part && mouse-down) { return #1b7cb0; }
        if (selected-part==part) { return #165581; }
        if (hover-part==part) { return #395772; }
        return part==0 ? #101e2b : #253647;
    }
    pure function rim(part: int) -> color {
        if (selected-part==part) { return #83ddff; }
        if (active(part)) { return #aeedff; }
        if (hover-part==part) { return #68b8e6; }
        return part==0 ? #768fa7 : #50657a;
    }
    border-radius: self.width / 2;
    background: #09121c;
    Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M17.5 14.7 A48 48 0 0 1 82.5 14.7 L69 28.1 A29 29 0 0 0 31 28.1 Z";
        fill:root.surface(1); stroke:root.rim(1); stroke-width:1px;
    }
    Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M82.5 85.3 A48 48 0 0 1 17.5 85.3 L31 71.9 A29 29 0 0 0 69 71.9 Z";
        fill:root.surface(2); stroke:root.rim(2); stroke-width:1px;
    }
    Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M14.7 82.5 A48 48 0 0 1 14.7 17.5 L28.1 31 A29 29 0 0 0 28.1 69 Z";
        fill:root.surface(3); stroke:root.rim(3); stroke-width:1px;
    }
    Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M85.3 17.5 A48 48 0 0 1 85.3 82.5 L71.9 69 A29 29 0 0 0 71.9 31 Z";
        fill:root.surface(4); stroke:root.rim(4); stroke-width:1px;
    }
    Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M44 14 L50 9 L56 14 M44 86 L50 91 L56 86 M14 44 L9 50 L14 56 M86 44 L91 50 L86 56";
        stroke:#c1d5e7; stroke-width:1.3px;
    }
    Rectangle {
        x:parent.width*0.24; y:parent.height*0.24; width:52%; height:52%;
        border-radius:self.width/2;
        background:root.surface(0);
        border-color:root.displaced ? #6ac7eb : root.rim(0); border-width:1px;
        if !root.displaced: Text {
            width:100%; height:100%; text:root.button==7 ? "L3" : "R3";
            horizontal-alignment:center; vertical-alignment:center;
            font-size:clamp(parent.width*0.38, 8px, 13px);
            font-weight:600; color:root.active(0) ? white : #c0d7eb;
        }
        if root.displaced: Path {
            width:100%; height:100%; viewbox-width:100; viewbox-height:100;
            stroke:#8cefff; stroke-width:1.5px;
            MoveTo { x:50; y:50; }
            LineTo { x:50 + 30 * root.dx; y:50 + 30 * root.dy; }
        }
        if root.displaced: Rectangle {
            width:36%; height:self.width;
            x:(parent.width - self.width)/2 + root.dx * parent.width * 0.30;
            y:(parent.height - self.height)/2 + root.dy * parent.height * 0.30;
            border-radius:self.width/2;
            border-width:1px;
            border-color:#c2f4ff; background:#0f577f;
            Rectangle {
                width:max(3px, parent.width * 0.5); height:self.width;
                x:(parent.width - self.width)/2; y:(parent.height - self.height)/2;
                border-radius:self.width/2; background:#79fff2;
            }
        }
    }
}

// Quick editor illustrations. The entire tile opens the behavior or its settings.
// lane: 0 analog, 1 directional, 2 wheel, 3 disabled, 4 linked menu.
// selected-part: 1..4 directions, 5 click, 6 touch, 7/8 wheel rotations.
component BehaviorMarks inherits Rectangle {
    in property<int> variant;
    in property<int> selected;
    if root.variant==1: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M42 15 L50 7 L58 15 M42 85 L50 93 L58 85 M15 42 L7 50 L15 58 M85 42 L93 50 L85 58";
        stroke:#7694af; stroke-width:1.8px;
    }
    if root.variant==1 && root.selected>=1 && root.selected<=4: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:root.selected==1 ? "M41 16 L50 7 L59 16" :
            root.selected==2 ? "M41 84 L50 93 L59 84" :
            root.selected==3 ? "M16 41 L7 50 L16 59" : "M84 41 L93 50 L84 59";
        stroke:#71e4ff; stroke-width:3px;
    }
    if root.variant==2: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M44 10 A41 41 0 0 0 24 81 M11 78 L24 81 L24 68";
        stroke:root.selected==7 ? #78dfff : #7497b5; stroke-width:2px;
    }
    if root.variant==2: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M56 10 A41 41 0 0 1 76 81 M76 68 L76 81 L89 78";
        stroke:root.selected==8 ? #78dfff : #7497b5; stroke-width:2px;
    }
    if root.variant==4: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M23 19 A41 41 0 0 1 77 19 M81 23 A41 41 0 0 1 81 77 M77 81 A41 41 0 0 1 23 81 M19 77 A41 41 0 0 1 19 23";
        stroke:#5cbbed; stroke-width:4px;
    }
}

component StickGuide inherits Rectangle {
    in property<float> dx;
    in property<float> dy;
    in property<int> variant;
    in property<int> selected;
    in property<bool> right-stick;
    in property<bool> hovered;
    private property<bool> moving: dx!=0 || dy!=0;
    private property<color> accent: variant==3 ? #75879b : moving ? #6ff2e3 : #65c8ff;
    border-radius:self.width/2; border-width:1px;
    border-color:hovered ? #73cafa : #445a6d;
    background:@radial-gradient(circle,#183753,#101b28);
    Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M18 50 H82 M50 18 V82 M26 26 L29 29 M74 26 L71 29 M26 74 L29 71 M74 74 L71 71";
        stroke:#54728b; stroke-width:1px;
    }
    if root.variant==0: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        commands:"M50 4 V11 M50 89 V96 M4 50 H11 M89 50 H96";
        stroke:root.accent; stroke-width:2px;
    }
    Rectangle {
        x:parent.width*0.18; y:parent.height*0.18; width:64%; height:64%;
        border-radius:self.width/2; border-width:1px; border-color:#3e6080;
    }
    BehaviorMarks { width:100%; height:100%; variant:root.variant; selected:root.selected; }
    if root.moving: Path {
        width:100%; height:100%; viewbox-width:100; viewbox-height:100;
        stroke:root.accent; stroke-width:2px;
        MoveTo { x:50; y:50; }
        LineTo { x:50 + root.dx*27; y:50 + root.dy*27; }
    }
    // Read the physical analog axes, independent of the configured Steam output.
    Rectangle {
        x:parent.width*(0.34 + 0.27*root.dx); y:parent.height*(0.34 + 0.27*root.dy);
        width:32%; height:32%; border-radius:self.width/2;
        border-width:1.5px; border-color:root.accent;
        background:@linear-gradient(160deg,#365573,#132534);
        Rectangle {
            x:3px; y:3px; width:parent.width - 6px; height:parent.height - 6px;
            border-radius:self.width/2; border-width:1px; border-color:#0e1e30;
            background:#182b3f;
            Text {
                width:100%; height:100%; horizontal-alignment:center; vertical-alignment:center;
                font-size:12px; font-weight:700; color:root.accent;
                text:root.right-stick ? "R" : "L";
            }
        }
    }
}

component TouchGuide inherits Rectangle {
    in property<int> side;
    in property<int> variant;
    in property<int> selected;
    in property<bool> touched;
    in property<bool> clicked;
    in property<bool> hovered;
    private property<color> accent: clicked ? #79f8e1 : variant==3 ? #768da2 : #69c9ff;
    private property<length> focus-x: self.width * (side==0 ? 0.26 : side==1 ? 0.74 : 0.5);
    border-width:1px; border-radius:11px;
    border-color:hovered || clicked ? self.accent : #566c82;
    background:@linear-gradient(180deg,#1d3245,#111d2a);
    Rectangle {
        x:root.side==1 ? parent.width/2 + 1px : 4px;
        y:4px; width:root.side==2 ? parent.width - 8px : parent.width/2 - 5px;
        height:parent.height - 8px; border-radius:7px;
        border-width:1px; border-color:root.accent;
        background:root.clicked ? #12a7fb : root.touched ? #225775 : root.variant==3 ? #233344 : #173d59;
    }
    Path {
        width:100%; height:100%; viewbox-width:128; viewbox-height:78;
        commands:"M12 12h2 M24 12h2 M36 12h2 M48 12h2 M60 12h2 M72 12h2 M84 12h2 M96 12h2 M108 12h2 M116 12h2 M12 64h2 M24 64h2 M36 64h2 M48 64h2 M60 64h2 M72 64h2 M84 64h2 M96 64h2 M108 64h2 M116 64h2";
        stroke:#8299b552; stroke-width:1.6px;
    }
    if root.side!=2: Rectangle {
        x:parent.width/2 - 0.5px; y:7px; height:parent.height - 14px; width:1px; background:#0c1827;
    }
    // The glyph is the editing target. Color follows physical contact.
    Rectangle {
        width:root.variant==0 || root.variant==3 ? 38px : 26px;
        height:self.width; x:root.focus-x - self.width/2; y:(parent.height - self.height)/2;
        if root.selected==5 || root.clicked: Path {
            width:100%; height:100%; viewbox-width:40; viewbox-height:40;
            commands:"M20 5 V23 M13 16 L20 23 L27 16 M6 26 V31 Q6 34 10 34 H30 Q34 34 34 31 V26";
            stroke:root.accent; stroke-width:2px;
        }
        if root.selected!=5 && !root.clicked: Path {
            width:100%; height:100%; viewbox-width:40; viewbox-height:40;
            commands:"M10 17 A10 10 0 1 1 30 17 M14 15 A6 6 0 1 1 26 15 M17 23 V13 A3 3 0 0 1 23 13 V20 L31 23 Q34 24 33 28 L30 36 H17 L8 26 Q7 22 11 22 L17 26";
            stroke:root.accent; stroke-width:1.7px;
        }
    }
    BehaviorMarks {
        x:root.focus-x - self.width/2; y:(parent.height - self.height)/2;
        width:root.side==2 ? 68px : 56px; height:self.width;
        variant:root.variant; selected:root.selected;
    }
}

export component Studio inherits Window {
    in property<string> window-caption: "SISR Studio"; title:window-caption; no-frame:true;
    in property<int> language-revision:0;
    pure callback localized(string,int)->string;
    pure function display-label(value:string)->string {
        return root.language-revision==0 ? value : root.localized(value,root.language-revision);
    }
    in property <image> brand;
    icon: root.brand;
    preferred-width:1400px;preferred-height:880px;min-width:1120px;min-height:720px;
    background:#0e141b;default-font-family:"Microsoft YaHei UI";default-font-size:13px;
    in property <[Tile]> tiles;
    // Motion plots change independently of the tile model, only while sampling.
    in property <image> scope-gyro;
    in property <image> scope-accel;
    in property <image> scope-pose;
    in property <[string]> scope-text;
    in-out property<string> entry;
    out property<int> frame-w:round(root.width/1px);
    out property<int> frame-h:round(root.height/1px);
    callback operate(string,int);
    // Window-relative logical pixels, valid only during the right-click callback.
    out property<int> context-x: -1;
    out property<int> context-y: -1;
    callback drag(int,int,int);
    callback macro-hit(int,int)->string;
    callback macro-gesture(int,int,int,int);
    callback macro-motion(int,int,int,int);
    callback macro-stop();
    in property<[MacroPiece]> macro-pieces;
    in property<int> macro-target: -1;
    in property<string> macro-rejection;
    callback macro-scroll(int);
    in property<int> macro-pos;
    in property<int> macro-max;
    in property<int> macro-left;
    in property<int> macro-top;
    in property<int> macro-width;
    callback scrolled(int,int,int);
    callback typed(string);callback capture(string)->bool;
    callback title-drag;
    in-out property <int> pointer-owner:0;
    public function cancel-interaction(){
        if root.timeline { root.macro-stop(); }
        root.pointer-owner=0;
    }
    in property <string> file;
    in property <bool> layout-loaded;
    in property <string> status;
    in property <string> notice;
    in property <int> notice-kind;
    in property <int> notice-id;
    in property <string> pad;
    in property <string> selection;
    in property <[string]> sets;
    in property <[Mapping]> rows;
    in property <[string]> keys;
    in-out property <int> selected:-1;
    in-out property <int> set-index:0;
    in-out property <int> category:0;
    in property <bool> dirty;
    in property <[bool]> pressed;
    in property <float> touch-x;
    in property <float> touch-y;
    in property <float> touch-x2;
    in property <float> touch-y2;
    in property <bool> touch-down;
    in property <bool> touch-down2;
    in property <bool> touch-click;
    in property <bool> touch-left;
    in property <bool> touch-right;
    in property <bool> touch-left-click;
    in property <bool> touch-right-click;
    in property <[SignalChip]> signals;
    in property <[SignalChip]> physical-signals;
    in property <SignalMore> physical-more;
    in property <SignalMore> signal-more;
    in property <bool> show-signals;
    in property <bool> output-seen;
    in property<string> signal-source;
    in property<string> signal-kbm;
    out property <bool> monitor: root.show-signals && !root.timeline && !root.modal;
    in property<int> mouse-sticks;
    in property<float> left-x;
    in property<float> left-y;
    in property<float> right-x;
    in property<float> right-y;
    in property <string> device;
    // Independent observations. The mode buttons only describe the target.
    in property <string> physical-model;
    in property <int> physical-count;
    in property <int> virtual-model;
    in property <bool> virtual-readback;
    in property <int> mode:1;
    in property <int> target-mode: -1;
    in property <bool> running;
    in property <bool> output-active;
    in property <bool> paused;
    in property <int> pending-release-mask;
    in property <bool> stopping;
    in property <int> output-stage;
    in-out property <string> input-name;
    in-out property <int> trigger-index;
    callback choose-trigger(int);
    callback clear;
    callback pair(int);
    in property <string> game:"Steam";
    in property <int> layout-game-id: -1;
    in property <[string]> catalog;
    in-out property <int> page;
    callback refresh;
    in property <[string]> folders;
    callback manage(int);
    in property <bool> timeline;
    in property <bool> modal; in property <bool> busy;
    in property <bool> block-sync: false;
    in property <bool> stale-mapping: false;
    in property <int> vscroll-max: 0;
    in-out property <int> vscroll-pos: 0;
    in property <int> vscroll-view: 600;
    callback vscroll-changed(int);
    in property <[string]> blocks;
    in property <int> block;
    in property <int> lane;
    in property <int> lane-count;
    in-out property <string> delay:"100";
    callback macro-action(int,int);
    in property <[string]> targets;
    in-out property <int> shown;
    in-out property <int> hidden;
    callback set-options(int,string);
    callback cursor(int,int);
    in-out property <bool> syncing;
    in-out property <int> sync-result;
    callback sync-toggle;
    in-out property <int> gyro;
    in property <bool> gyro-available;
    in-out property <bool> passthrough:true;
    in property <string> startup-check;
    in-out property <bool> game-mode;
    callback gyro-mode(int);
    callback follow(string,bool);
    callback toggle;
    callback change-mode(int);
    callback hot(string);
    callback open-file;
    callback save;
    callback undo;
    callback change-set(int);
    callback select-row(int);
    callback switch-tab(int);
    callback assign(int);


    controller:=FocusScope {
        key-pressed(event)=>{
            if root.startup-check != "" { return accept; }
            if root.timeline && root.pointer-owner == 1 {
                root.cancel-interaction();
                if event.text==Key.Escape { return accept; }
            }
            if root.capture(event.text){return accept;}
            if event.text==Key.Escape {root.operate("escape",0);return accept;}
            if event.text==Key.PageUp {root.operate("pageup",0);return accept;}
            if event.text==Key.PageDown {root.operate("pagedown",0);return accept;}
            if root.timeline && !root.modal && event.modifiers.control {
                if event.text=="c" || event.text=="C" {root.operate("ma:10",0);return accept;}
                if event.text=="v" || event.text=="V" {root.operate("ma:14",0);return accept;}
            }
            if event.modifiers.control && event.text=="z" {root.operate("undo",0);return accept;}
            if event.modifiers.control && event.text=="y" {root.operate("redo",0);return accept;}
            if event.modifiers.control && event.text=="s" {root.operate("apply",0);return accept;}
            return reject;
        }
        TouchArea {
            scroll-event(ev)=>{
                if ev.delta-y != 0px {
                    root.scrolled(
                        round(self.mouse-x/1px),
                        round(self.mouse-y/1px),
                        ev.delta-y > 0px ? -max(1, round(ev.delta-y / 60px)) : max(1, round(-ev.delta-y / 60px))
                    );
                }
                return accept;
            }
        }
        for t[n] in root.tiles: Rectangle {
            private property<bool> first-contact: t.kind==13 && root.touch-down && (root.touch-x<0.5 ? 0 : 2)==t.seq;
            private property<bool> second-contact: t.kind==13 && root.touch-down2 && (root.touch-x2<0.5 ? 0 : 2)==t.seq;
            private property<bool> touched: first-contact || second-contact || (t.kind==13 && t.seq==1 && root.touch-down);
            private property<bool> held: t.kind==13 ? root.touch-click && (touched || t.seq==1) : t.kind!=9 && t.kind!=11 && t.kind!=12 && t.pad>=0 && t.pad<root.pressed.length && root.pressed[t.pad];
            private property<bool> gyro-lit: t.kind==7 && root.gyro-available;
            // Only the press and release of the same sector constitute a click.
            private property<float> ux: t.kind==9 ? 100 * (hit.mouse-x/self.width - 0.5) : 0;
            private property<float> uy: t.kind==9 ? 100 * (hit.mouse-y/self.height - 0.5) : 0;
            private property<float> rr: ux*ux + uy*uy;
            private property<int> part: rr>2401 ? -1 : rr<=729 ? 0 :
                rr<784 || abs(abs(ux) - abs(uy))<1.8 ? -1 :
                abs(uy)>abs(ux) ? (uy<0 ? 1 : 2) : (ux<0 ? 3 : 4);
            private property<int> started: -1;
            private property<bool> valid-hit: t.kind!=9 || (part>=0 && started==part);
            private property<string> target-action: t.kind!=9 || part==0 ? t.action : "pad:" + ((t.pad==7 ? 17 : 21) + part);
            private property<bool> hoverable:t.action!="" && t.action!="block" && t.action!="title" && t.action!="closequick" && t.action!="mlist:" && t.action!="livepane" && t.action!="snappane" && (t.action!="dismiss" || (t.w<190 && t.h<=60)) && t.kind!=2 && t.kind!=14 && t.kind!=15;
            x:t.x*1px; y:t.y*1px;
            width:t.w*1px; height:t.h*1px;
            border-radius:t.radius*1px;
            background:t.kind==9 ? transparent : self.gyro-lit ? (hit.pressed ? #1277aa : hit.has-hover ? #229ddb : #007fbf) : self.held ? #12a7fb : self.touched ? #225775 : hit.pressed && self.hoverable ? #165782 : hit.has-hover && self.hoverable ? #315172 : t.kind==5 ? @linear-gradient(180deg,#24a7ff,#1984d4) : t.bg;
            border-color:self.gyro-lit ? #82dfff : self.held ? #8cedff : self.touched ? #55b6dd : t.edge;
            border-width:t.edge.alpha>0 || self.held ? 1px:0px;
            if self.first-contact: Rectangle {
                x:(parent.width - 8px)*clamp(root.touch-x*2 - t.seq/2,0,1); y:(parent.height - 8px)*root.touch-y;
                width:8px; height:8px; border-radius:4px; background:#cff5ff; border-width:1px; border-color:#087aad;
            }
            if self.second-contact: Rectangle {
                x:(parent.width - 8px)*clamp(root.touch-x2*2 - t.seq/2,0,1); y:(parent.height - 8px)*root.touch-y2;
                width:8px; height:8px; border-radius:4px; background:#cff5ff; border-width:1px; border-color:#087aad;
            }
            if t.kind==14: Rectangle {
                private property<float> ratio: hit.pressed ? clamp((hit.mouse-x - 9px)/(self.width - 18px),0,1) : t.seq / 100000.0;
                width:100%; height:100%;
                Rectangle {x:9px; y:12px; height:5px; width:parent.width - 18px; background:#484952;border-radius:3px;}
                Rectangle {x:9px; y:12px; height:5px; width:(parent.width - 18px)*parent.ratio; background:#549fff;border-radius:3px;}
                Rectangle {x:(parent.width - 18px)*parent.ratio;y:5px;width:18px;height:18px;border-radius:9px;background:white;}
            }
            if t.kind==1: Image {width:100%;height:100%;source:t.photo;image-fit:contain;}
            if t.kind==15: Image {width:100%;height:100%;source:t.photo;image-fit:fill;}
            if t.kind==17: Image {
                width:100%;height:100%;image-fit:t.seq==2 ? contain : fill;
                source:t.seq==0 ? root.scope-gyro : t.seq==1 ? root.scope-accel : root.scope-pose;
            }
            if t.kind==2: Rectangle {background:@radial-gradient(circle,#10354f77,#0e141b00);}
            if t.kind==10: Rectangle {
                width:100%; height:100%; clip:true;
                private property<bool> physical: t.seq==0;
                Text { x:13px; y:2px; width:108px; height:17px;
                    text:root.display-label(parent.physical ? "实体手柄" : "手柄 · 键盘 · 鼠标");
                    color:parent.physical ? #76ceff : #d6e6f5; font-size:12px; font-weight:600; vertical-alignment:center; }
                Text { x:13px; y:18px; width:108px; height:16px; overflow:elide;
                    text:root.display-label(parent.physical ? "原生输入" : root.signal-source=="" ? "虚拟输出" : root.signal-source);
                    color:parent.physical ? #85a4bc : #aabfd3; font-size:10px;vertical-alignment:center; }
                Rectangle { x:114px; y:7px; width:1px; height:22px; background:#2b3c4b; }
                if (t.seq==0 ? root.physical-signals : root.signals).length==0: Text {
                    x:124px; width:parent.width - 132px; height:100%; overflow:elide;
                    text:root.display-label(parent.physical ? (root.physical-count==0 ? "等待实体手柄连接" : "按下手柄按键或移动摇杆") :
                        root.game-mode ? (root.signal-kbm=="" ? "Steam 游戏直连，等待可读取的手柄或键鼠输出" : "游戏直连 · 仅显示可读的 Steam 手柄和系统合成键鼠") :

                        root.stopping ? "正在停止虚拟输出" :
                        root.paused ? "虚拟输出已暂停" :
                        root.signal-source!="" && root.signal-source!="未启动" && root.signal-source!="等待输出" ?
                            (root.signal-kbm=="" ? "等待手柄输出信号" : "等待手柄、键盘或鼠标输出  ·  " + root.signal-kbm) :
                        !root.running ? "虚拟输出已停止" :
                        root.signal-kbm!="" ? "等待虚拟手柄连接  ·  " + root.signal-kbm :
                        !root.output-active ? "等待虚拟输出启动" :
                        "等待手柄、键盘或鼠标输出");
                    color:#859aaf; font-size:12px;vertical-alignment:center;
                }
                for chip in (t.seq==0 ? root.physical-signals : root.signals): Rectangle {
                    x:chip.offset*1px; y:5px; width:chip.size*1px; height:26px; border-radius:5px;
                    private property <color> accent: chip.preview ? #66cdff : chip.keyboard ? #67f0d8 : chip.mouse ? #c4a7ff : #ffca64;
                    background: chip.preview ? (chip.held ? #214463 : #1b2a38) :
                        chip.keyboard ? (chip.held ? #1c4543 : #182c2d) :
                        chip.mouse ? (chip.held ? #362c57 : #231f36) :
                        (chip.held ? #4a391a : #2b2418);
                    border-color: chip.held ? self.accent :
                        chip.preview ? #2f465c :
                        chip.keyboard ? #2c4f4f :
                        chip.mouse ? #433a66 : #524227;
                    border-width:1px;
                    Text {x:7px; width:20px; height:100%; font-family:"Segoe MDL2 Assets";font-size:14px;
                        text:chip.keyboard ? "\u{e765}" : chip.mouse ? "\u{e962}" : chip.preview ? "\u{e7fc}" : "\u{e8ab}";
                        color:parent.accent;vertical-alignment:center;}
                    Text {x:28px; width:parent.width - 30px; height:100%; font-size:12px; overflow:elide; color:chip.held ? #ffffff : parent.accent;
                        text:root.display-label(chip.label);vertical-alignment:center;}
                }
            }
            if t.kind==9: StickDial {
                width:100%; height:100%;
                button:t.pad;
                keys:root.pressed;
                dx:t.pad==7 ? root.left-x : root.right-x;
                dy:t.pad==7 ? root.left-y : root.right-y;
                selected-part:t.selected-part;
                hover-part:hit.has-hover ? parent.part : -1;
                mouse-down:hit.pressed;
            }
            if t.kind==11: StickGuide {
                width:min(parent.width,parent.height) - 10px; height:self.width;
                x:(parent.width - self.width)/2; y:(parent.height - self.height)/2;
                right-stick:t.pad==8; variant:t.lane; selected:t.selected-part;
                dx:t.pad==7 ? root.left-x : root.right-x;
                dy:t.pad==7 ? root.left-y : root.right-y;
                hovered:hit.has-hover;
            }
            if t.kind==12: TouchGuide {
                width:parent.width - 12px; height:min(parent.height - 10px,self.width*0.61);
                x:(parent.width - self.width)/2; y:(parent.height - self.height)/2;
                side:t.seq; variant:t.lane; selected:t.selected-part;
                touched:t.seq==0 ? root.touch-left : t.seq==1 ? root.touch-right : root.touch-down;
                clicked:t.seq==0 ? root.touch-left-click : t.seq==1 ? root.touch-right-click : root.touch-click;
                hovered:hit.has-hover;
            }
            if t.kind==7: Path {
                x:parent.width*0.18; y:parent.height*0.18; width:64%; height:64%; viewbox-width:24; viewbox-height:24;
                stroke:root.gyro-available ? #ffffff : #8396a9; stroke-width:1.6px;
                commands:"M14 2 L7 22 M7 6 C0 6 0 13 10 15 C23 18 27 9 13 7";
            }
            if t.kind==7: Rectangle {x:parent.width*0.4;y:parent.height*0.4;width:20%;height:20%;border-radius:10px;background:root.gyro-available ? #aafffa : #6e8599;}
            if t.kind==4 && t.seq==1: Path {width:100%;height:100%;
                stroke:t.ink;stroke-width:t.bold?1.6px:1px;
                MoveTo{x:t.align==0?0:t.w; y:t.radius==0?0:t.h;}
                LineTo{x:t.align==0?t.w:0; y:t.radius==0?t.h:0;}
            }
            if t.kind==4 && t.seq!=1: Path {width:100%;height:100%;
                stroke:t.ink;stroke-width:t.bold?1.6px:1px;
                MoveTo{x: t.align==0?0:t.w; y:t.radius==0?0:t.h;}
                LineTo{x:t.align==0?max(0,t.w - t.font):min(t.font,t.w);y:t.radius==0?0:t.h;}
                LineTo{x:t.align==0?t.w - min(16,t.font/3):min(16,t.font/3);y:t.radius==0?t.h:0;}
                LineTo{x:t.align==0?t.w:0;y:t.radius==0?t.h:0;}
            }
            if t.kind==16: Path {
                width:100%; height:100%; viewbox-width:100; viewbox-height:180;
                fill:#202d3b; stroke:#778fa4; stroke-width:1.4px;
                commands:"M10 34 Q10 3 55 3 Q99 3 99 34 L99 132 C99 160 76 177 55 177 C34 177 10 160 10 132 Z";
            }
            if t.kind==16: Path {
                width:100%; height:100%; viewbox-width:100; viewbox-height:180;
                fill:#35485b; stroke:#778fa4; stroke-width:1.4px;
                commands:"M10 34 Q10 3 55 3 Q99 3 99 34 L99 79 H10 Z M55 3 V79 M10 86 H6 Q2 86 2 95 Q2 104 6 104 H10 Z M10 112 H6 Q2 112 2 121 Q2 130 6 130 H10 Z";
            }
            if t.kind==16: Path {
                width:100%; height:100%; viewbox-width:100; viewbox-height:180;
                fill:#152332; stroke:#88a6bf; stroke-width:1.4px;
                commands:"M49 24 C49 16 61 16 61 24 V50 C61 58 49 58 49 50 Z";
            }
            if t.kind==16: Path {
                width:100%; height:100%; viewbox-width:100; viewbox-height:180;
                fill:#66caff; stroke:transparent; stroke-width:1.4px;
                commands:"M47 12 L55 2 L63 12 Z M47 62 H63 L55 72 Z";
            }
            if t.clock: ClockFace {
                x:9px; y:(parent.height - self.height)/2; ink:t.ink;
            }
            if t.label!="" || t.kind==18:Text {
                x:t.clock ? 18px : 0px; width:parent.width - self.x; height:100%;
                text:t.kind==18 ? root.scope-text[t.seq] : t.icon || t.verbatim ? t.label : root.display-label(t.label);
                wrap:root.language-revision!=0 && !t.verbatim && t.h>=t.font*3 ? word-wrap : no-wrap;
                color:parent.held?#fff:t.ink; overflow:elide;
                horizontal-alignment:t.align==1?center:t.align==2?right:left;
                vertical-alignment:center;font-weight:t.bold?700:400;
                font-family:t.icon?"Segoe MDL2 Assets":t.kind==18 && t.seq>=2 && t.seq<19 ? "Consolas" : "Microsoft YaHei UI";
                font-size:t.kind==8?12.6px:t.font*1px;
            }
            hit:=TouchArea {width:100%;height:100%;
                enabled:t.action!="";
                mouse-cursor:t.action=="block" || t.action=="title" || t.action=="mlist:" || t.action=="livepane" || t.action=="snappane" || (t.action=="dismiss" && (t.w>=190 || t.h>60)) || (t.kind==9 && parent.part<0) ? default : pointer;
                scroll-event(ev)=>{
                    if ev.delta-y != 0px {
                        root.scrolled(
                            t.x + round(self.mouse-x/1px),
                            t.y + round(self.mouse-y/1px),
                            ev.delta-y > 0px ? -max(1, round(ev.delta-y / 60px)) : max(1, round(-ev.delta-y / 60px))
                        );
                    }
                    return accept;
                }
                pointer-event(e)=>{
                    if e.kind==PointerEventKind.down {
                        root.pointer-owner=e.button==PointerEventButton.left ? 1 : e.button==PointerEventButton.right ? 2 : 0;
                    }
                    if e.kind==PointerEventKind.up && e.button==PointerEventButton.left && t.kind==14 && root.pointer-owner==1 {
                        root.operate(t.action + ":" + round(100000 * clamp((self.mouse-x - 9px)/(self.width - 18px),0,1)),0);
                    }
                    if e.kind==PointerEventKind.up {root.pointer-owner=0;}
                    if e.kind==PointerEventKind.down && t.kind==9 {parent.started=parent.part;}
                    if e.kind==PointerEventKind.up && e.button==PointerEventButton.right && parent.valid-hit
                       && self.mouse-x>=0px && self.mouse-x<self.width
                       && self.mouse-y>=0px && self.mouse-y<self.height {
                        if t.kind==15 {
                            root.operate(t.action + ":rclick:" + round(10000 * clamp(self.mouse-x/self.width,0,1)) + ":" + round(10000 * clamp(self.mouse-y/self.height,0,1)), 1);
                        } else {
                            root.context-x=t.x + round(self.mouse-x/1px);
                            root.context-y=t.y + round(self.mouse-y/1px);
                            root.operate(parent.target-action,1);
                            root.context-x=-1;
                            root.context-y=-1;
                        }
                    }
                    if e.kind==PointerEventKind.down && e.button==PointerEventButton.left {
                        controller.focus();
                        if t.action=="title" {root.title-drag();}
                        if t.kind==15 {
                            root.operate(t.action + ":down:" + round(10000 * clamp(self.mouse-x/self.width,0,1)) + ":" + round(10000 * clamp(self.mouse-y/self.height,0,1)), 0);
                        }
                    }
                    if e.kind==PointerEventKind.cancel {parent.started=-1;root.cancel-interaction();}
                }
                moved=>{
                    if self.pressed && t.kind==15 && root.pointer-owner==1 {
                        root.operate(t.action + ":drag:" + round(10000 * clamp(self.mouse-x/self.width,0,1)) + ":" + round(10000 * clamp(self.mouse-y/self.height,0,1)), 0);
                    }
                }
                clicked=>{if parent.valid-hit && t.kind!=14 && t.kind!=15 && t.kind!=6 && t.action!="block" && t.action!="title" {root.operate(parent.target-action,0);}}
                double-clicked=>{
                    if t.kind==15 {
                        root.operate(t.action + ":add_at:" + round(10000 * clamp(self.mouse-x/self.width,0,1)) + ":" + round(10000 * clamp(self.mouse-y/self.height,0,1)), 2);
                    } else {
                        root.operate(t.action,2);
                    }
                }
            }
            if t.kind==3: TextInput {
                x:8px;width:parent.width - 16px;height:parent.height;
                font-size:t.font*1px;color:#f0f4ff;vertical-alignment:center;
                horizontal-alignment:t.align==1?center:left;single-line:true;text <=> root.entry;
                accepted=>{root.operate("ok",0);}
                edited=>{root.typed(self.text);}
            }
        }
        // This stays mounted while the tile model changes during scrolling.
        if root.timeline && !root.modal && root.startup-check == "": Rectangle {
            x: root.macro-left * 1px; y: root.macro-top * 1px;
            width: root.macro-width * 1px; height: 306px;
            area := Rectangle {
                x:0px; y:0px; width: 100%; height: 264px; clip: true;
                private property<length> ax;
                private property<length> ay;
                private property<string> source;
                private property<bool> active: plane.pressed && root.pointer-owner == 1 && (abs(plane.mouse-x - ax) >= 4px || abs(plane.mouse-y - ay) >= 4px);
                if area.active && area.source == "": Rectangle {
                    x: min(area.ax,plane.mouse-x); y: min(area.ay,plane.mouse-y);
                    width: abs(area.ax - plane.mouse-x); height: abs(area.ay - plane.mouse-y);
                    background: #26a8ff33; border-color:#45c2ff; border-width:1px;
                }
                if area.active && area.source != "" && root.macro-pieces.length>0: Rectangle {
                    x:0; y:0; width:100%; height:260px;
                    background:#192531;
                    // Draw the insertion at its actual size. The original model
                    // stays underneath this opaque, clipped layer for hit tests.
                    Rectangle {
                        x:0; y:root.macro-target*67px + 2px; width:100%; height:59px;
                        background:#1c3446; border-radius:4px;
                    }
                    for p in root.macro-pieces: Rectangle {
                        // Bound the settling motion to the 6px gutter. Sliding
                        // a whole width underneath the new slot hides its text.
                        private property<length> eased-x:p.x*1px;
                        animate eased-x { duration: 95ms; easing:ease-out; }
                        x:p.x*1px + (p.moving ? 0px : clamp((self.eased-x - p.x*1px)*0.04, -2px, 2px));
                        y:p.y*1px;
                        width:p.w*1px; height:34px; border-radius:3px;
                        background:p.bg; border-width:p.edge.alpha>0 ? 1px : 0px; border-color:p.edge;
                        if p.lead: Rectangle {
                            x:parent.x < 4px ? 0px : -4px; y:-4px;
                            width:2px; height:42px; border-radius:1px; background:#68dbff;
                        }
                        if p.clock: ClockFace { x:9px; y:(parent.height - self.height)/2; ink:p.ink; }
                        Text {
                            x:p.clock ? 18px : 0px; width:parent.width - self.x; height:100%;
                            text:root.display-label(p.label); color:p.ink; font-family:"Microsoft YaHei UI"; font-size:12px; overflow:elide;
                            horizontal-alignment:center; vertical-alignment:center;
                        }
                    }
                }
                plane := TouchArea {
                    width:100%; height:100%;
                    mouse-cursor: area.active && area.source!="" ? move : crosshair;
                    moved=>{
                        if area.active && area.source!="" {
                            root.macro-motion(round(area.ax/1px),round(area.ay/1px),round(self.mouse-x/1px),round(self.mouse-y/1px));
                        }
                    }
                    pointer-event(e)=>{
                        if e.kind == PointerEventKind.down && e.button == PointerEventButton.left {
                            controller.focus(); root.macro-stop(); root.pointer-owner = 1;
                            area.ax = self.mouse-x; area.ay = self.mouse-y;
                            area.source = root.macro-hit(round(area.ax/1px),round(area.ay/1px));
                        }
                        if e.kind == PointerEventKind.up && e.button == PointerEventButton.left && root.pointer-owner == 1 {
                            root.pointer-owner = 0;
                            root.macro-gesture(round(area.ax/1px),round(area.ay/1px),round(self.mouse-x/1px),round(self.mouse-y/1px));
                            root.macro-stop();
                        }
                        if e.kind == PointerEventKind.cancel {root.cancel-interaction();}
                    }
                    double-clicked=>{if area.source != "" {root.operate("block:edit",2);}}
                    scroll-event(e)=>{
                        if root.pointer-owner == 0 { root.macro-scroll(root.macro-pos + round((-e.delta-y - e.delta-x)/1px)); }
                        return accept;
                    }
                }
            }
            if area.active && area.source!="" && root.macro-rejection!="": Rectangle {
                x:0px; y:260px; width:100%; height:22px; background:#192531;
                Text { text:root.display-label(root.macro-rejection); font-size:12px; color:#ffb573; vertical-alignment:center; }
            }
            bar := Rectangle {
                y:282px; width:100%; height:20px;
                private property<length> grip;
                private property<length> travel:max(1px,self.width - thumb.width);
                Rectangle { y:6px; height:8px; width:100%; background:#0c151e; border-radius:4px; }
                thumb := Rectangle {
                    x: bar.travel * root.macro-pos / max(1,root.macro-max); y:4px;
                    width:max(40px,parent.width * root.macro-width / max(1,root.macro-width + root.macro-max)); height:12px;
                    background:root.macro-max == 0 ? #37495a : slide.pressed ? #28afff : slide.has-hover ? #83bad9 : #6085a3;
                    border-radius:6px;
                }
                slide:=TouchArea {
                    width:100%; height:100%; mouse-cursor:pointer;
                    pointer-event(e)=>{
                        if e.kind == PointerEventKind.down && e.button == PointerEventButton.left {
                            root.pointer-owner = 1;
                            bar.grip = self.mouse-x >= thumb.x && self.mouse-x <= thumb.x + thumb.width ? self.mouse-x - thumb.x : thumb.width / 2;
                            root.macro-scroll(round(root.macro-max * clamp((self.mouse-x - bar.grip)/bar.travel,0,1)));
                        }
                        if e.kind == PointerEventKind.up {root.pointer-owner=0;}
                        if e.kind == PointerEventKind.cancel {root.cancel-interaction();}
                    }
                    moved=>{
                        if self.pressed && root.pointer-owner == 1 {
                            root.macro-scroll(round(root.macro-max * clamp((self.mouse-x - bar.grip)/bar.travel,0,1)));
                        }
                    }
                    scroll-event(e)=>{root.macro-scroll(root.macro-pos + round((-e.delta-y - e.delta-x)/1px));return accept;}
                }
            }
        }
        if root.vscroll-max > 0 && root.startup-check == "": Rectangle {
            x: root.width - 15px; y: 48px; width: 12px; height: max(40px, root.height - 84px);
            border-radius: 6px;
            background: sb-hit.has-hover || sb-hit.pressed ? #1a222d : #11161d;
            private property<length> thumb-h: clamp(self.height * root.vscroll-view / max(1, root.vscroll-view + root.vscroll-max), 34px, self.height);
            private property<length> travel: max(1px, self.height - self.thumb-h);
            Rectangle {
                x: 2px;
                y: parent.travel * clamp(root.vscroll-pos / max(1, root.vscroll-max), 0, 1);
                width: parent.width - 4px;
                height: parent.thumb-h;
                border-radius: 4px;
                background: sb-hit.pressed ? #42a5f5 : sb-hit.has-hover ? #7292b8 : #4b5d73;
            }
            sb-hit:=TouchArea {
                width: 100%; height: 100%;
                mouse-cursor: pointer;
                scroll-event(ev)=>{
                    if ev.delta-y != 0px {
                        root.scrolled(
                            round((parent.x + self.mouse-x)/1px),
                            round((parent.y + self.mouse-y)/1px),
                            ev.delta-y > 0px ? -max(1, round(ev.delta-y / 60px)) : max(1, round(-ev.delta-y / 60px))
                        );
                    }
                    return accept;
                }
                pointer-event(e)=>{
                    if e.kind == PointerEventKind.down && e.button == PointerEventButton.left {
                        controller.focus();
                        root.pointer-owner = 1;
                        root.vscroll-changed(round(root.vscroll-max * clamp((self.mouse-y - parent.thumb-h / 2) / parent.travel, 0, 1)));
                    }
                    if e.kind == PointerEventKind.up { root.pointer-owner = 0; }
                    if e.kind == PointerEventKind.cancel { root.cancel-interaction(); }
                }
                moved=>{
                    if self.pressed && root.pointer-owner == 1 {
                        root.vscroll-changed(round(root.vscroll-max * clamp((self.mouse-y - parent.thumb-h / 2) / parent.travel, 0, 1)));
                    }
                }
            }
        }
    }
    if root.monitor: Rectangle {
        x:root.width - (root.input-name=="" ? 0px : 435px) - 48px;
        y:root.height - 101px; width:40px; height:72px;
        for info[row] in [root.physical-more,root.signal-more]: Rectangle {
            visible:info.hidden-count>0;
            y:5px + 36px * row; width:40px; height:26px; border-radius:5px;
            background:more-hit.has-hover ? #275779 : #233344;
            border-color:more-hit.has-hover ? #65c4ff : #415568; border-width:1px;
            Text {text:"+" + info.hidden-count; color:#d3e9fd; font-size:12px;
                width:100%;height:100%;horizontal-alignment:center;vertical-alignment:center;}
            more-hit:=TouchArea {width:100%;height:100%;mouse-cursor:pointer;}
            if more-hit.has-hover: Rectangle {
                x:parent.width - self.width; y:-self.height - 9px;
                width:446px; height:details.preferred-height;
                border-color:#425971; border-width:1px; border-radius:7px; background:#172330;
                details:=VerticalLayout {
                    width:parent.width; padding:15px; spacing:7px;
                    Text {text:root.display-label(row==0 ? "实体手柄" : "手柄 · 键盘 · 鼠标"); color:#ffffff; font-weight:700; font-size:14px;}
                    Text {text:root.display-label("正在按住"); color:#6dcbff; font-size:11px;}
                    Text {text:root.display-label(info.held=="" ? "无" : info.held); wrap:word-wrap; color:#f2f6fa; font-size:13px;}
                    Rectangle {height:1px; background:#344659;}
                    Text {text:root.display-label("最近松开"); color:#9bb1c5; font-size:11px;}
                    Text {text:root.display-label(info.recent=="" ? "无" : info.recent); wrap:word-wrap; color:#bfd1df; font-size:12px;}
                }
            }
        }
    }
    if root.startup-check != "": Rectangle {
        y: 44px; height: root.height - 44px; width: root.width;
        background: #10151af8;
        Text { text:root.display-label(root.startup-check); color: #adddff; font-size: 16px; horizontal-alignment: center; vertical-alignment: center; }
        TouchArea { }
    }
    if root.notice != "": Rectangle {
        width: min(620px, root.width - 64px); height: 54px;
        x: (root.width - self.width)/2; y: root.height - self.height - 48px;
        background: #1d2935; border-width: 1px; border-color: #405365; border-radius: 6px;
        Rectangle {
            x: 1px; y: 4px; width: 4px; height: parent.height - 8px; border-radius: 2px;
            background: root.notice-kind < 0 ? #ff826a : root.notice-kind > 0 ? #9aca45 : #42baff;
        }
        Text {
            x: 18px; width: parent.width - 32px; height: parent.height;
            text:root.display-label(root.notice); color: #f2f6fc; wrap: word-wrap; overflow: elide;
            font-size: 14px; vertical-alignment: center;
        }
    }
    forward-focus:controller;
}
}
