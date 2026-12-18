$PBExportHeader$n_hoist.sru
forward
global type n_hoist from nonvisualobject
end type
end forward

global type n_hoist from nonvisualobject
end type
global n_hoist n_hoist

forward prototypes
public subroutine of_hoist ()
end prototypes

public subroutine of_hoist ();// The target looks in dock.pbl before crane.pbl, so the crane is the one in dock.pbl, even here.
n_crane lnv_crane  // => ref dock.pbl/n_crane.sru::n_crane
lnv_crane = create n_crane  // => call dock.pbl/n_crane.sru::n_crane
lnv_crane.of_lift(10)  // => call dock.pbl/n_crane.sru::n_crane.of_lift
f_ballast(2)  // => call dock.pbl/f_ballast.srf::f_ballast
end subroutine
