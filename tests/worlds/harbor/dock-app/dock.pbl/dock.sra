$PBExportHeader$dock.sra
forward
global type dock from application
end type
global transaction sqlca
global message message
end forward

global variables
n_berth gnv_berth  // => ref dock-kit:kit.pbl/n_berth.sru::n_berth
end variables

global type dock from application
end type
global dock dock

event open;gnv_berth = create n_berth  // => call dock-kit:kit.pbl/n_berth.sru::n_berth
Open(w_dock)  // => call dock.pbl/w_dock.srw::w_dock.open; ref dock.pbl/w_dock.srw::w_dock
end event
