slint::slint! {
#[edition = "1.19"]
export struct Mapping { source:string, trigger:string, output:string }
export struct Tile {
    x:int, y:int, w:int, h:int, radius:int, align:int, font:int, bold:bool,
    bg:color, ink:color, edge:color, label:string, action:string, icon:bool,
    pad:int, kind:int, lane:int, seq:int, photo:image,
}
export component Studio inherits Window {
    title:"Steam Input Studio Rust"; no-frame:true;
    preferred-width:1400px;preferred-height:880px;min-width:1120px;min-height:720px;
    background:#0e141b;default-font-family:"Microsoft YaHei UI";default-font-size:13px;
    in property <[Tile]> tiles;
    in-out property<string> entry;
    out property<int> frame-w:round(root.width/1px);
    out property<int> frame-h:round(root.height/1px);
    callback operate(string,int);
    callback drag(int,int,int);
    callback drop-index(int,int,int)->int;
    private property<length> gap:0px;
    callback scrolled(int,int,int);
    callback typed(string);callback capture(string)->bool;
    callback title-drag;
    private property<int> dragging:-1;
    private property<int> row-drag:-1;
    private property<length> offset:0px;
    private property<int> destination:-1;
    private property<length> origin:0px;
    in property <string> file;
    in property <string> status;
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
    in property <string> device;
    in property <int> mode:1;
    in property <bool> running;
    in property <bool> output-active;
    in-out property <string> input-name;
    in-out property <int> trigger-index;
    callback choose-trigger(int);
    callback clear;
    callback pair(int);
    in property <string> game:"Steam";
    in property <[string]> catalog;
    in-out property <int> page;
    callback refresh;
    in property <[string]> folders;
    in-out property <int> copy-index:-1;
    callback duplicate(int,int);
    callback pick(int);
    callback manage(int);
    in property <bool> timeline;
    in property <bool> modal; in property <bool> busy;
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
    callback sync-toggle;
    in-out property <int> gyro;
    in-out property <bool> passthrough:true;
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
        key-pressed(event)=>{if root.capture(event.text){return accept;}
            if event.text==Key.Escape {root.operate("escape",0);return accept;}
            if event.modifiers.control && event.text=="z" {root.operate("undo",0);return accept;}
            if event.modifiers.control && event.text=="y" {root.operate("redo",0);return accept;}
            if event.modifiers.control && event.text=="s" {root.operate("apply",0);return accept;}
            return reject;
        }
        TouchArea {
            scroll-event(ev)=>{root.scrolled(round(self.mouse-x/1px),round(self.mouse-y/1px),ev.delta-y>0px?-1:1);return accept;}
        }
        for t[n] in root.tiles: Rectangle {
            private property<bool> held: t.pad>=0 && t.pad<root.pressed.length && root.pressed[t.pad];
            private property<bool> same:t.kind==6 && t.lane==root.row-drag;
            private property<bool> moving:same && t.seq==root.dragging;
            private property<length> shift:!same ? 0px : moving ? root.offset : t.seq>root.dragging && t.seq<=root.destination ? -root.gap : t.seq<root.dragging && t.seq>=root.destination ? root.gap : 0px;
            x:t.x*1px + shift; y:t.y*1px;
            z:moving?1000:0;
            width:t.w*1px; height:t.h*1px;
            border-radius:t.radius*1px;
            background:self.held ? #12a7fb : hit.pressed && t.action!="" && t.action!="block" && t.action!="dismiss" && t.action!="closequick" && t.action!="title" ? #165782 : hit.has-hover && t.action!="" && t.action!="block" && t.action!="title" && t.action!="closequick" && (t.action!="dismiss" || t.w<190) && t.kind!=2 ? #315172 : t.kind==5 ? @linear-gradient(180deg,#24a7ff,#1984d4) : t.bg;
            border-color:self.held ? #8cedff : t.edge;
            border-width:t.edge.alpha>0 || self.held ? 1px:0px;
            if t.kind==1: Image {width:100%;height:100%;source:t.photo;image-fit:contain;}
            if t.kind==2: Rectangle {background:@radial-gradient(circle,#10354f77,#0e141b00);}
            if t.kind==7: Path {
                x:parent.width*0.18; y:parent.height*0.18; width:64%; height:64%; viewbox-width:24; viewbox-height:24;
                stroke:#f5fbff; stroke-width:1.6px;
                commands:"M14 2 L7 22 M7 6 C0 6 0 13 10 15 C23 18 27 9 13 7";
            }
            if t.kind==7: Rectangle {x:parent.width*0.4;y:parent.height*0.4;width:20%;height:20%;border-radius:10px;background:#49bfff;}
            if t.kind==4: Path {width:100%;height:100%;
                stroke:t.ink;stroke-width:t.bold?1.6px:1px;
                MoveTo{x: t.align==0?0:t.w; y:t.radius==0?0:t.h;}
                LineTo{x:t.align==0?max(0,t.w - t.font):min(t.font,t.w);y:t.radius==0?0:t.h;}
                LineTo{x:t.align==0?t.w - 16:16;y:t.radius==0?t.h:0;}
                LineTo{x:t.align==0?t.w:0;y:t.radius==0?t.h:0;}
            }
            if t.label!="":Text {width:100%;height:100%;
                text:t.label;color:parent.held?#fff:t.ink; overflow:elide;
                horizontal-alignment:t.align==1?center:t.align==2?right:left;
                vertical-alignment:center;font-weight:t.bold?700:400;
                font-family:t.icon?"Segoe MDL2 Assets":"Microsoft YaHei UI";
                font-size:t.kind==8?12.6px:t.font*1px;
            }
            hit:=TouchArea {width:100%;height:100%;
                enabled:t.action!="";
                mouse-cursor:t.action=="block" || t.action=="title"?default:pointer;
                scroll-event(ev)=>{root.scrolled(t.x + round(self.mouse-x/1px),t.y + round(self.mouse-y/1px),ev.delta-y>0px?-1:1);return accept;}
                pointer-event(e)=>{
                    if e.kind==PointerEventKind.down && e.button==PointerEventButton.right {root.operate(t.action,1);}
                    if e.kind==PointerEventKind.down && e.button==PointerEventButton.left {
                        controller.focus();
                        if t.action=="title" {root.title-drag();}
                        if t.kind==6 {root.gap=(t.w+6)*1px;root.row-drag=t.lane;root.dragging=t.seq;root.origin=self.mouse-x;root.destination=t.seq;}
                    }
                    if e.kind==PointerEventKind.up && e.button==PointerEventButton.left && root.dragging>=0 {
                        root.drag(t.lane,t.seq,root.destination);root.dragging=-1;root.row-drag=-1;root.offset=0px;
                    }
                    if e.kind==PointerEventKind.cancel {root.row-drag=-1;root.dragging=-1;root.offset=0px;}
                }
                moved=>{
                    if self.pressed && parent.moving {
                        root.offset+=self.mouse-x - root.origin;
                        root.destination=root.drop-index(t.lane,t.seq,t.x + t.w/2 + round(root.offset / 1px));
                    }
                }
                clicked=>{if t.kind!=6 && t.action!="block" && t.action!="title" {root.operate(t.action,0);}}
                double-clicked=>{root.operate(t.action,2);}
            }
            if t.kind==3: TextInput {
                x:8px;width:parent.width - 16px;height:parent.height;
                font-size:t.font*1px;color:#f0f4ff;vertical-alignment:center;
                horizontal-alignment:t.align==1?center:left;single-line:true;text <=> root.entry;
                accepted=>{root.operate("ok",0);}
                edited=>{root.typed(self.text);}
            }
        }
    }
    forward-focus:controller;
}
}
