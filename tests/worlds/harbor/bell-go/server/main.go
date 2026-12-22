package main

import (
	"context"

	"google.golang.org/grpc"
	"harbor.example/bell-go/bellpb"
)

// The tower answers the rpcs of the bells.
type tower struct {
	bellpb.UnimplementedBellServiceServer  // => inherits bellpb/bell_grpc.pb.go::UnimplementedBellServiceServer; ref bellpb/bell_grpc.pb.go::UnimplementedBellServiceServer
}

func (t *tower) RingBell(ctx context.Context, in *bellpb.RingRequest) (*bellpb.RingReply, error) {  // => overrides bellpb/bell_grpc.pb.go::UnimplementedBellServiceServer.RingBell; ref bellpb/bell.pb.go::RingReply; ref bellpb/bell.pb.go::RingRequest; ref ::tower; contract bell-proto:harbor/bell/v1/bell.proto::BellService.RingBell
	return &bellpb.RingReply{Rung: in.GetTimes() > 0}, nil  // => call bellpb/bell.pb.go::RingReply; call bellpb/bell.pb.go::RingRequest.GetTimes; field bellpb/bell.pb.go::RingReply.Rung; field bell-proto:harbor/bell/v1/bell.proto::RingRequest.times; field bell-proto:harbor/bell/v1/bell.proto::RingReply.rung
}

func (t *tower) TestBell(ctx context.Context, in *bellpb.RingRequest) (*bellpb.RingReply, error) {  // => overrides bellpb/bell_grpc.pb.go::UnimplementedBellServiceServer.TestBell; ref bellpb/bell.pb.go::RingReply; ref bellpb/bell.pb.go::RingRequest; ref ::tower; contract bell-proto:harbor/bell/v1/bell.proto::BellService.TestBell
	return &bellpb.RingReply{Rung: in.BellId != ""}, nil  // => call bellpb/bell.pb.go::RingReply; field bellpb/bell.pb.go::RingReply.Rung; field bellpb/bell.pb.go::RingRequest.BellId; field bell-proto:harbor/bell/v1/bell.proto::RingReply.rung; field bell-proto:harbor/bell/v1/bell.proto::RingRequest.bell_id
}

// The contract has no rpc of this name.
func (t *tower) Polish() {}  // => ref ::tower

// A type that answers no rpc can have a function with the name of one.
type toy struct{}

func (t *toy) RingBell() {}  // => ref ::toy

func main() {
	s := grpc.NewServer()
	bellpb.RegisterBellServiceServer(s, &tower{})  // => call bellpb/bell_grpc.pb.go::RegisterBellServiceServer; call ::tower
}
