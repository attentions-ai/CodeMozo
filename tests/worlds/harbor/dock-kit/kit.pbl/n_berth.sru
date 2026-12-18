$PBExportHeader$n_berth.sru
forward
global type n_berth from nonvisualobject
end type
type os_slot from structure within n_berth
end type
end forward

type os_slot from structure
	long		depth
end type

global type n_berth from nonvisualobject
end type
global n_berth n_berth

type prototypes
Function long DockLight (long al_x) Library "harbor.dll"
end prototypes

type variables
protected os_slot istr_slot  // => ref ::n_berth.os_slot
end variables

forward prototypes
public function integer of_moor (long al_berth)
public function integer of_moor (long al_berth, string as_name)
public subroutine of_light ()
end prototypes

public function integer of_moor (long al_berth);return of_moor(al_berth, "")
end function

public function integer of_moor (long al_berth, string as_name);os_slot lstr_slot  // => ref ::n_berth.os_slot
lstr_slot.depth = al_berth  // => field ::n_berth.os_slot.depth
return 1
end function

public subroutine of_light ();DockLight(1)  // => call ::n_berth.DockLight
end subroutine
