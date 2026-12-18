$PBExportHeader$w_dock.srw
forward
global type w_dock from w_base
end type
type cb_ok from w_base`cb_ok within w_dock
end type
type cb_sail from commandbutton within w_dock
end type
type tab_1 from w_base`tab_1 within w_dock
end type
type tabpage_1 from w_base`tabpage_1 within tab_1
end type
type cb_go from w_base`cb_go within tabpage_1
end type
end forward

global type w_dock from w_base  // => inherits dock-kit:kit.pbl/w_base.srw::w_base
cb_sail cb_sail
end type
global w_dock w_dock

forward prototypes
public subroutine wf_sail ()
end prototypes

public subroutine wf_sail ();long ll_depth
ll_depth = f_tide("north")  // => call dock-kit:kit.pbl/f_tide.srf::f_tide
gnv_berth.of_moor(1, "north")  // => call dock-kit:kit.pbl/n_berth.sru::n_berth.of_moor; ref dock.pbl/dock.sra::gnv_berth
cb_sail.event clicked()  // => call ::w_dock.cb_sail.clicked
// The button on the tab page is the one this window writes again.
tab_1.tabpage_1.cb_go.event clicked()  // => call ::w_dock.cb_go.clicked
end subroutine

event open;wf_sail()  // => call ::w_dock.wf_sail
end event

type cb_ok from w_base`cb_ok within w_dock  // => inherits dock-kit:kit.pbl/w_base.srw::w_base.cb_ok
end type

event clicked;call super::clicked  // => call dock-kit:kit.pbl/w_base.srw::w_base.cb_ok.clicked; overrides dock-kit:kit.pbl/w_base.srw::w_base.cb_ok.clicked
wf_sail()  // => call ::w_dock.wf_sail
end event

type cb_sail from commandbutton within w_dock
end type

event clicked;parent.TriggerEvent("ue_tide")  // => call dock-kit:kit.pbl/w_base.srw::w_base.ue_tide
end event

type tab_1 from w_base`tab_1 within w_dock  // => inherits dock-kit:kit.pbl/w_base.srw::w_base.tab_1
end type

type tabpage_1 from w_base`tabpage_1 within tab_1  // => inherits dock-kit:kit.pbl/w_base.srw::w_base.tabpage_1
end type

type cb_go from w_base`cb_go within tabpage_1  // => inherits dock-kit:kit.pbl/w_base.srw::w_base.cb_go
end type

event clicked;call super::clicked  // => call dock-kit:kit.pbl/w_base.srw::w_base.cb_go.clicked; overrides dock-kit:kit.pbl/w_base.srw::w_base.cb_go.clicked
return 1
end event
