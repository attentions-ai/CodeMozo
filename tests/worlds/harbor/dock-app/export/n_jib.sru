$PBExportHeader$n_jib.sru
forward
global type n_jib from n_crane
end type
end forward

global type n_jib from n_crane  // => inherits dock.pbl/n_crane.sru::n_crane; inherits crane.pbl/n_crane.sru::n_crane
end type
global n_jib n_jib

forward prototypes
public subroutine of_swing ()
end prototypes

public subroutine of_swing ();// An object kept outside every library belongs to no target, so either crane may be its parent.
this.of_lift(1)  // => call dock.pbl/n_crane.sru::n_crane.of_lift; call crane.pbl/n_crane.sru::n_crane.of_lift
of_lift(2)  // => call dock.pbl/n_crane.sru::n_crane.of_lift; call crane.pbl/n_crane.sru::n_crane.of_lift
end subroutine
