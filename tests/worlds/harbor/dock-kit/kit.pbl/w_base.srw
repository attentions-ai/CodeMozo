$PBExportHeader$w_base.srw
forward
global type w_base from window
end type
type cb_ok from commandbutton within w_base
end type
type tab_1 from tab within w_base
end type
type tabpage_1 from userobject within tab_1
end type
type cb_go from commandbutton within tabpage_1
end type
end forward

global type w_base from window
integer width = 800
event ue_tide ( string as_when )
cb_ok cb_ok
tab_1 tab_1
end type
global w_base w_base

type variables
n_berth inv_berth  // => ref kit.pbl/n_berth.sru::n_berth
end variables

forward prototypes
public function integer of_open ()
end prototypes

public function integer of_open ();return inv_berth.of_moor(1)  // => call kit.pbl/n_berth.sru::n_berth.of_moor; field ::w_base.inv_berth
end function

type cb_ok from commandbutton within w_base
end type

event clicked;of_open()  // => call ::w_base.of_open
parent.event ue_tide("now")  // => call ::w_base.ue_tide
end event

type tab_1 from tab within w_base
tabpage_1 tabpage_1
end type

type tabpage_1 from userobject within tab_1
cb_go cb_go
end type

type cb_go from commandbutton within tabpage_1
end type

event clicked;return 0
end event
