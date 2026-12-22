import grpc

import bell_pb2  # => import bell_pb2.py::
import bell_pb2_grpc  # => import bell_pb2_grpc.py::


def ring(address):
    stub = bell_pb2_grpc.BellServiceStub(grpc.insecure_channel(address))  # => call bell_pb2_grpc.py::BellServiceStub; call bell_pb2_grpc.py::BellServiceStub.__init__
    return stub.RingBell(bell_pb2.RingRequest(bell_id="north"))  # => field bell_pb2_grpc.py::BellServiceStub.RingBell; web bell-go:server/main.go::tower.RingBell


def bells(stub: bell_pb2_grpc.BellServiceStub):  # => ref bell_pb2_grpc.py::BellServiceStub
    return list(stub.ListBells(bell_pb2.ListRequest()))  # => field bell_pb2_grpc.py::BellServiceStub.ListBells; web serve.py::Bells.ListBells


# Two towers answer this rpc, so the call goes to the rpc of the contract.
def test(stub: bell_pb2_grpc.BellServiceStub):  # => ref bell_pb2_grpc.py::BellServiceStub
    return stub.TestBell(bell_pb2.RingRequest())  # => field bell_pb2_grpc.py::BellServiceStub.TestBell; web bell-proto:harbor/bell/v1/bell.proto::BellService.TestBell
