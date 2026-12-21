package main

import (
	"context"

	"google.golang.org/grpc"
	pb "harbor.example/bell-go/bellpb"
)

func ring(ctx context.Context, conn grpc.ClientConnInterface) bool {
	client := pb.NewBellServiceClient(conn)  // => call bell-go:bellpb/bell_grpc.pb.go::NewBellServiceClient
	reply, _ := client.RingBell(ctx, &pb.RingRequest{BellId: "north", Times: 2})  // => call bell-go:bellpb/bell.pb.go::RingRequest; call bell-go:bellpb/bell_grpc.pb.go::BellServiceClient.RingBell; field bell-go:bellpb/bell.pb.go::RingRequest.BellId; field bell-go:bellpb/bell.pb.go::RingRequest.Times; web bell-go:server/main.go::tower.RingBell; field bell-proto:harbor/bell/v1/bell.proto::RingRequest.bell_id; field bell-proto:harbor/bell/v1/bell.proto::RingRequest.times
	return reply.GetRung()  // => call bell-go:bellpb/bell.pb.go::RingReply.GetRung; field bell-proto:harbor/bell/v1/bell.proto::RingReply.rung
}

// Two towers answer this rpc, so the call goes to the rpc of the contract.
func test(ctx context.Context, client pb.BellServiceClient) bool {  // => ref bell-go:bellpb/bell_grpc.pb.go::BellServiceClient
	reply, _ := client.TestBell(ctx, &pb.RingRequest{})  // => call bell-go:bellpb/bell.pb.go::RingRequest; call bell-go:bellpb/bell_grpc.pb.go::BellServiceClient.TestBell; web bell-proto:harbor/bell/v1/bell.proto::BellService.TestBell
	return reply.Rung  // => field bell-go:bellpb/bell.pb.go::RingReply.Rung; field bell-proto:harbor/bell/v1/bell.proto::RingReply.rung
}

// Nobody answers this rpc.
func mute(ctx context.Context, conn grpc.ClientConnInterface) {
	pb.NewBellServiceClient(conn).MuteBell(ctx, &pb.RingRequest{})  // => call bell-go:bellpb/bell.pb.go::RingRequest; call bell-go:bellpb/bell_grpc.pb.go::BellServiceClient.MuteBell; call bell-go:bellpb/bell_grpc.pb.go::NewBellServiceClient; web bell-proto:harbor/bell/v1/bell.proto::BellService.MuteBell
}
